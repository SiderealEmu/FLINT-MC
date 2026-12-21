//! Items, tags and the vanilla data pack.
//!
//! The item table is generated Rust (`items_gen.rs`): one static entry per Java item id with
//! the default components the game logic needs. Tags are resolved at generation time and
//! turned into bitsets on first use. Data-pack files (loot tables, recipes...) are stored
//! deflated one by one and inflated only when something asks for them.
#![allow(dead_code)] // some fields are used by later milestones (enchanting, furnaces...)

use std::collections::HashMap;
use std::sync::OnceLock;

pub use super::items_gen::{COMPONENT_TYPES, ENTITY_TYPES, ITEMS, MOB_EFFECTS, POTION_TYPES};

/// Java entity type id by name.
pub fn entity_type(name: &str) -> i32 {
    ENTITY_TYPES.iter().position(|&n| n == name).map_or(0, |i| i as i32)
}

/// "No block" marker in `ItemInfo::block`.
pub const NONE: u16 = u16::MAX;

pub struct Food {
    pub nutrition: u8,
    pub saturation: f32,
    /// Can be eaten with a full hunger bar.
    pub always: bool,
}

/// Which blocks a tool rule applies to.
pub enum BlockSet {
    /// Index into the block tags.
    Tag(u16),
    /// Block indices (registry order of `blocks.bin`).
    Blocks(&'static [u16]),
}

impl BlockSet {
    pub fn contains(&self, block: u16) -> bool {
        match self {
            BlockSet::Tag(t) => tags().block_tag(*t as usize).contains(block),
            BlockSet::Blocks(b) => b.contains(&block),
        }
    }
}

pub struct ToolRule {
    pub blocks: BlockSet,
    /// Mining speed for these blocks, or negative when the rule does not set one.
    pub speed: f32,
    /// 1: correct tool for drops, 0: explicitly not, 2: the rule does not say.
    pub correct: u8,
}

pub struct Tool {
    pub default_speed: f32,
    pub damage_per_block: u8,
    pub rules: &'static [ToolRule],
}

impl Tool {
    /// Mining speed against a block (vanilla `Tool.getMiningSpeed`).
    pub fn speed(&self, block: u16) -> f32 {
        self.rules.iter().find(|r| r.speed >= 0.0 && r.blocks.contains(block)).map_or(self.default_speed, |r| r.speed)
    }
    /// Whether this tool gets drops from a block that requires the correct tool.
    pub fn correct_for_drops(&self, block: u16) -> bool {
        self.rules.iter().find(|r| r.correct != 2 && r.blocks.contains(block)).is_some_and(|r| r.correct == 1)
    }
}

/// Equipment slots (vanilla `EquipmentSlot`), as stored in `ItemInfo::equip_slot`.
pub mod slot {
    pub const NONE: u8 = 0;
    pub const MAINHAND: u8 = 1;
    pub const OFFHAND: u8 = 2;
    pub const FEET: u8 = 3;
    pub const LEGS: u8 = 4;
    pub const CHEST: u8 = 5;
    pub const HEAD: u8 = 6;
    pub const BODY: u8 = 7;
    pub const SADDLE: u8 = 8;
}

pub struct ItemInfo {
    pub name: &'static str,
    /// The vanilla Java class (BlockItem, SwordItem, BucketItem...), for item behaviours.
    pub class: &'static str,
    pub max_stack: u8,
    pub max_damage: u16,
    /// Default block state placed, or NONE.
    pub block: u16,
    /// Block state placed against a wall (torches, signs, heads...), or NONE.
    pub wall_block: u16,
    pub food: Option<Food>,
    /// Ticks to consume, 0 when the item is not consumable.
    pub consume_ticks: u16,
    pub use_anim: u8,
    /// `on_consume_effects` JSON, or "".
    pub on_consume: &'static str,
    /// Main-hand attribute modifiers (added to the player's base 1.0 damage and 4.0 speed).
    pub attack_damage: f32,
    pub attack_speed: f32,
    pub armor: f32,
    pub toughness: f32,
    pub knockback_resistance: f32,
    pub equip_slot: u8,
    pub enchantable: u8,
    pub tool: Option<&'static Tool>,
    /// Item left after use (bowl after stew), or "".
    pub remainder: &'static str,
    pub fire_resistant: bool,
    /// Durability lost per hit (the `weapon` component), 0 when the item is not a weapon.
    pub weapon_damage: u8,
    /// Shields: can block attacks while used.
    pub blocks_attacks: bool,
    /// `cooking_fuel` burn ticks in a furnace and in a smoker or blast furnace (0: not a fuel).
    pub fuel: [u16; 2],
    /// `cooking_fuel` speed multiplier in a furnace and in a smoker or blast furnace.
    pub fuel_speed: [f32; 2],
    /// `brewing_fuel` uses (0: not a brewing fuel) and speed multiplier.
    pub brew_uses: u8,
    pub brew_speed: f32,
    /// English display name ("Diamond Sword").
    pub display: &'static str,
    /// `repairable` items: an item name or `#tag`, several separated by spaces ("" when none).
    pub repairable: &'static str,
    /// `provides_trim_material`: the trim material (armor trim addition), or "".
    pub trim_material: &'static str,
    /// `provides_banner_patterns`: the banner pattern tag a loom pattern item unlocks, or "".
    pub banner_patterns: &'static str,
    pub bedrock_id: i16,
    pub bedrock_meta: u16,
    /// Bedrock treats the item as its block (the item stack carries the block's runtime id).
    pub bedrock_block: bool,
}

#[inline]
pub fn item(id: u16) -> &'static ItemInfo {
    &ITEMS[id as usize]
}

/// Java item id by name (with or without `minecraft:`).
pub fn item_id(name: &str) -> Option<u16> {
    static M: OnceLock<HashMap<&'static str, u16>> = OnceLock::new();
    let m = M.get_or_init(|| ITEMS.iter().enumerate().map(|(i, it)| (it.name, i as u16)).collect());
    m.get(name.strip_prefix("minecraft:").unwrap_or(name)).copied()
}

/// The item that places a block (for pick-block and drops), by block index.
pub fn item_for_block(block: u16) -> Option<u16> {
    static M: OnceLock<HashMap<u16, u16>> = OnceLock::new();
    let m = M.get_or_init(|| {
        let reg = super::blocks::registry();
        let mut m = HashMap::new();
        for (i, it) in ITEMS.iter().enumerate() {
            for s in [it.block, it.wall_block] {
                if s != NONE {
                    m.entry(reg.block_index(s)).or_insert(i as u16);
                }
            }
        }
        m
    });
    m.get(&block).copied()
}

/// Java item id for a Bedrock (runtime id, meta) pair.
pub fn item_from_bedrock(id: i16, meta: u16) -> Option<u16> {
    static M: OnceLock<HashMap<(i16, u16), u16>> = OnceLock::new();
    let m = M.get_or_init(|| {
        let mut m = HashMap::new();
        for (i, it) in ITEMS.iter().enumerate() {
            m.entry((it.bedrock_id, it.bedrock_meta)).or_insert(i as u16);
        }
        m
    });
    m.get(&(id, meta)).or_else(|| m.get(&(id, 0))).copied()
}

// ---------- tags ----------

pub struct Bits(Vec<u64>);

impl Bits {
    pub const fn empty() -> Self {
        Bits(Vec::new())
    }
    #[inline]
    pub fn contains(&self, i: u16) -> bool {
        self.0.get(i as usize / 64).is_some_and(|w| w >> (i % 64) & 1 != 0)
    }
    fn set(&mut self, i: usize) {
        if self.0.len() <= i / 64 {
            self.0.resize(i / 64 + 1, 0);
        }
        self.0[i / 64] |= 1 << (i % 64);
    }
}

pub struct Tags {
    block: Vec<(&'static str, Bits)>,
    item: Vec<(&'static str, Bits)>,
    /// Name -> position in `block` / `item` (the first of that name), for lookups by name.
    block_ix: HashMap<&'static str, usize>,
    item_ix: HashMap<&'static str, usize>,
}

impl Tags {
    pub fn block_tag(&self, i: usize) -> &Bits {
        &self.block[i].1
    }
    /// A block tag by name (without `#minecraft:`).
    pub fn block(&self, name: &str) -> Option<&Bits> {
        let n = name.trim_start_matches('#');
        let n = n.strip_prefix("minecraft:").unwrap_or(n);
        self.block_ix.get(n).map(|&i| &self.block[i].1)
    }
    pub fn item(&self, name: &str) -> Option<&Bits> {
        let n = name.trim_start_matches('#');
        let n = n.strip_prefix("minecraft:").unwrap_or(n);
        self.item_ix.get(n).map(|&i| &self.item[i].1)
    }
}

pub fn tags() -> &'static Tags {
    static T: OnceLock<Tags> = OnceLock::new();
    T.get_or_init(|| {
        static RAW: &[u8] = include_bytes!("../../assets/tags.bin");
        let mut i = 0;
        let u16_at = |i: &mut usize| {
            *i += 2;
            u16::from_le_bytes([RAW[*i - 2], RAW[*i - 1]])
        };
        let read = |i: &mut usize| {
            let n = u16_at(i);
            (0..n)
                .map(|_| {
                    let len = RAW[*i] as usize;
                    let name = std::str::from_utf8(&RAW[*i + 1..*i + 1 + len]).unwrap();
                    *i += 1 + len;
                    let count = u16_at(i);
                    let mut bits = Vec::new();
                    for _ in 0..count {
                        let id = u16_at(i) as usize;
                        if bits.len() <= id / 64 {
                            bits.resize(id / 64 + 1, 0u64);
                        }
                        bits[id / 64] |= 1 << (id % 64);
                    }
                    (name, Bits(bits))
                })
                .collect::<Vec<_>>()
        };
        let mut block = read(&mut i);
        let item = read(&mut i);
        // Blocks plugins add are in the tags that say how they are mined, and in no other:
        // their tool's, and the ones a vanilla block of the same tool material is in.
        let r = super::blocks::registry();
        let witness = |name: &str| r.block(name).map(|b| r.block_index(b.default));
        for (k, (c, _, _)) in r.custom().enumerate() {
            let needs = tier_witness(c.tier).and_then(witness);
            for (name, bits) in &mut block {
                let tool = name.strip_prefix("mineable/").is_some_and(|t| c.tool == Some(t));
                let tier = (name.starts_with("needs_") || name.starts_with("incorrect_for_")) && needs.is_some_and(|w| bits.contains(w));
                if tool || tier {
                    bits.set(r.vanilla_blocks + k);
                }
            }
        }
        let index = |v: &[(&'static str, Bits)]| {
            let mut m = HashMap::new();
            for (i, (k, _)) in v.iter().enumerate() {
                m.entry(*k).or_insert(i);
            }
            m
        };
        let (block_ix, item_ix) = (index(&block), index(&item));
        Tags { block, item, block_ix, item_ix }
    })
}

/// The vanilla block whose tool-material tags (`needs_stone_tool`, `incorrect_for_wooden_tool`
/// and the like) a plugin block of this tier is put in: None for tier 0 (any tool).
pub fn tier_witness(tier: u8) -> Option<&'static str> {
    match tier {
        0 => None,
        1 => Some("iron_ore"),
        2 => Some("diamond_ore"),
        _ => Some("obsidian"),
    }
}

// ---------- per-block extras ----------

pub struct BlockExtra {
    pub friction: f32,
    pub speed_factor: f32,
    pub jump_factor: f32,
    pub blast_resistance: f32,
    pub class: &'static str,
    /// Loot table path ("blocks/torch"), or "" for blocks that drop nothing.
    pub loot: &'static str,
}

/// By block index.
pub fn block_extra(block: u16) -> &'static BlockExtra {
    static T: OnceLock<Vec<BlockExtra>> = OnceLock::new();
    &T.get_or_init(|| {
        static RAW: &[u8] = include_bytes!("../../assets/block_extra.bin");
        let n = u16::from_le_bytes([RAW[0], RAW[1]]) as usize;
        let mut i = 2;
        let f = |i: &mut usize| {
            *i += 4;
            f32::from_le_bytes(RAW[*i - 4..*i].try_into().unwrap())
        };
        let mut rows: Vec<BlockExtra> = (0..n)
            .map(|_| {
                let (friction, speed_factor, jump_factor, blast_resistance) = (f(&mut i), f(&mut i), f(&mut i), f(&mut i));
                let mut s8 = || {
                    let len = RAW[i] as usize;
                    let s = std::str::from_utf8(&RAW[i + 1..i + 1 + len]).unwrap();
                    i += 1 + len;
                    s
                };
                let class = s8();
                let loot = s8();
                BlockExtra { friction, speed_factor, jump_factor, blast_resistance, class, loot }
            })
            .collect();
        // Blocks plugins add: their template's row, with their own blast resistance and loot.
        for (c, _, template) in super::blocks::registry().custom() {
            let t = &rows[template as usize];
            let row = BlockExtra { blast_resistance: c.blast_resistance.unwrap_or(t.blast_resistance), loot: c.loot, ..*t };
            rows.push(row);
        }
        rows
    })[block as usize]
}

// ---------- data pack ----------

/// A vanilla data-pack file by path without extension, e.g. "loot_table/blocks/stone".
/// The data pack comes from Mojang's server jar on first start (see `crate::vanilla`).
pub fn datapack_json(path: &str) -> Option<serde_json::Value> {
    serde_json::from_slice(&crate::vanilla::datapack().get(path)?).ok()
}

/// Paths of data-pack files under a folder, e.g. "recipe/".
pub fn datapack_list(prefix: &str) -> impl Iterator<Item = &'static str> + '_ {
    crate::vanilla::datapack().names().filter(move |k| k.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_tags_and_datapack() {
        let sword = item(item_id("diamond_sword").unwrap());
        assert_eq!((sword.max_stack, sword.max_damage), (1, 1561));
        assert_eq!(sword.attack_damage, 6.0);
        let pick = item(item_id("iron_pickaxe").unwrap()).tool.unwrap();
        let reg = super::super::blocks::registry();
        let stone = reg.block_index(reg.block("stone").unwrap().default);
        let diamond_ore = reg.block_index(reg.block("diamond_ore").unwrap().default);
        let dirt = reg.block_index(reg.block("dirt").unwrap().default);
        assert_eq!(pick.speed(stone), 6.0);
        assert!(pick.correct_for_drops(diamond_ore));
        assert!(!pick.correct_for_drops(dirt));
        let wood = item(item_id("wooden_pickaxe").unwrap()).tool.unwrap();
        assert!(!wood.correct_for_drops(diamond_ore));
        assert_eq!(item(item_id("bread").unwrap()).food.as_ref().unwrap().nutrition, 5);
        assert!(tags().block("mineable/pickaxe").unwrap().contains(stone));
        let t = datapack_json("loot_table/blocks/diamond_ore").unwrap();
        assert_eq!(t["type"], "minecraft:block");
        assert_eq!(item_for_block(stone), item_id("stone"));
        assert_eq!(item(item_id("torch").unwrap()).wall_block, reg.block("wall_torch").unwrap().default);
    }
}
