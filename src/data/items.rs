//! Items, tags and the vanilla data pack.
//!
//! The item table is generated Rust (`items_gen.rs`): one static entry per Java item id with
//! the default components the game logic needs. Tags are resolved at generation time and
//! turned into bitsets on first use. Data-pack files (loot tables, recipes...) are stored
//! deflated one by one and inflated only when something asks for them.
#![allow(dead_code)] // some fields are used by later milestones (enchanting, furnaces...)

use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::HashMap;
use std::sync::OnceLock;

pub use super::items_gen::{COMPONENT_TYPES, ENTITY_TYPES, ITEMS, MOB_EFFECTS, POTION_TYPES};

/// Java entity type id by name.
pub fn entity_type(name: &str) -> i32 {
    ENTITY_TYPES.iter().position(|&n| n == name).map_or(0, |i| i as i32)
}

/// "No block" marker in `ItemInfo::block`.
pub const NONE: u16 = u16::MAX;

#[derive(Clone)]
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

#[derive(Clone)]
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
    static M: OnceLock<FxHashMap<&'static str, u16>> = OnceLock::new();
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

#[derive(PartialEq)]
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
    block_ix: FxHashMap<&'static str, usize>,
    item_ix: FxHashMap<&'static str, usize>,
    /// The plugins' items in each item tag, by their ids, which have no numbers: sorted.
    own: HashMap<&'static str, Vec<String>>,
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
    /// A number that is another one when other items are in an item tag.
    pub fn item_tag_mark(&self, name: &str) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        (self.item(name).map(|b| &b.0), self.own_items(name)).hash(&mut h);
        h.finish()
    }
    /// The plugins' items in an item tag, as `item` names it.
    pub fn own_items(&self, name: &str) -> &[String] {
        let n = name.trim_start_matches('#');
        let n = n.strip_prefix("minecraft:").unwrap_or(n);
        #[cfg(test)]
        if let Some((_, own)) = OWN_IN_TEST.with(|t| t.get()).iter().find(|(tag, _)| *tag == n) {
            return own;
        }
        self.own.get(n).map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
type OwnInTags = &'static [(&'static str, Vec<String>)];

#[cfg(test)]
thread_local! {
    static OWN_IN_TEST: std::cell::Cell<OwnInTags> = const { std::cell::Cell::new(&[]) };
}

/// On this thread, plugins' items are in these item tags (none: as it was).
#[cfg(test)]
pub fn put_in_tags(own: &[(&'static str, &str)]) {
    let in_tag = |tag: &str| own.iter().filter(|o| o.0 == tag).map(|o| o.1.to_string()).collect::<Vec<_>>();
    let own: Vec<_> = own.iter().map(|(tag, _)| (*tag, in_tag(tag))).collect();
    OWN_IN_TEST.with(|t| t.set(Box::leak(own.into_boxed_slice())));
}

/// The block and item tags in use: vanilla's, or rebuilt with the data packs' changes
/// (`rebuild_tags`). A rebuilt set is leaked: references to it live as long as the server.
static CURRENT_TAGS: std::sync::atomic::AtomicPtr<Tags> = std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

pub fn tags() -> &'static Tags {
    let p = CURRENT_TAGS.load(std::sync::atomic::Ordering::Acquire);
    if !p.is_null() {
        // SAFETY: only `rebuild_tags` stores here, a pointer from `Box::leak` that is never freed.
        return unsafe { &*p };
    }
    vanilla_tags()
}

/// Rebuild the block and item tags from the data pack files (`datapack_json`, which sees the
/// packs' merged tags), after the data packs changed. `extra` lists the tags the packs have
/// (`minecraft:` left out), by registry "block" or "item". With no pack tags at all
/// vanilla's own set comes back.
pub fn rebuild_tags(pack_tags: bool, extra: &[(&str, String)]) {
    use std::sync::atomic::Ordering;
    if !pack_tags {
        CURRENT_TAGS.store(vanilla_tags() as *const Tags as *mut Tags, Ordering::Release);
        return;
    }
    let (base, now) = (vanilla_tags(), tags());
    let names = |v: &[(&'static str, Bits)], reg: &str| -> Vec<&'static str> {
        let mut out: Vec<&'static str> = v.iter().map(|(k, _)| *k).collect();
        let known = if reg == "item" { &now.item_ix } else { &now.block_ix };
        for (r, name) in extra {
            if *r == reg && !out.iter().any(|k| k == name) {
                out.push(known.get_key_value(name.as_str()).map_or_else(|| &*Box::leak(name.clone().into_boxed_str()), |(k, _)| *k));
            }
        }
        out
    };
    let mut block = resolve_tags("block", &names(&base.block, "block"), &|n| {
        let r = super::blocks::registry();
        r.block(n).map(|b| r.block_index(b.default) as usize)
    });
    let item = resolve_tags("item", &names(&base.item, "item"), &|n| item_id(n).map(|i| i as usize));
    add_plugin_blocks(&mut block.found);
    // (The tags in use are never freed: anything may hold on to them.)
    if block.found == now.block && item.found == now.item && item.own == now.own {
        return;
    }
    let mut tags = Tags::new(block.found, item.found);
    tags.own = item.own;
    let new = Box::new(tags);
    CURRENT_TAGS.store(Box::leak(new), Ordering::Release);
}

/// The data packs' tags are all in place: what was worked out from the old ones is to be
/// worked out again (`reloaded.rs`).
pub fn tags_changed() {
    OVERLAY_LOAD.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
}

/// Each tag's members, read from the data pack JSON (nested tags followed). A tag with a
/// missing required entry is none, as in vanilla's `TagLoader`: it leaves its place to a
/// nameless empty one, as tool rules go by the tags' places. (A plugin's item has no number of its
/// own to list: those are listed by their ids.)
fn resolve_tags(reg: &str, names: &[&'static str], id: &(dyn Fn(&str) -> Option<usize> + Sync)) -> Resolved {
    fn walk(reg: &str, name: &str, id: &dyn Fn(&str) -> Option<usize>, depth: u8, out: &mut Bits, own: &mut Vec<String>) -> bool {
        let Some(j) = datapack_json(&format!("tags/{reg}/{name}")) else { return false };
        for v in j.get("values").and_then(|v| v.as_array()).into_iter().flatten() {
            let (s, required) = match v {
                serde_json::Value::String(s) => (s.as_str(), true),
                serde_json::Value::Object(o) => (o.get("id").and_then(|x| x.as_str()).unwrap_or(""), o.get("required").and_then(|x| x.as_bool()).unwrap_or(true)),
                _ => continue,
            };
            let ok = match s.strip_prefix('#') {
                Some(t) => depth < 32 && walk(reg, t.strip_prefix("minecraft:").unwrap_or(t), id, depth + 1, out, own),
                None => match id(s.strip_prefix("minecraft:").unwrap_or(s)) {
                    Some(i) => {
                        out.set(i);
                        true
                    }
                    None if reg == "item" && crate::plugin::content::get().is_some_and(|c| c.item(s).is_some()) => {
                        own.push(s.to_string());
                        true
                    }
                    None => false,
                },
            };
            if !ok && required {
                return false;
            }
        }
        true
    }
    let mut out = Resolved { found: Vec::with_capacity(names.len()), own: HashMap::new() };
    let read = crate::game::crew::map(names, 16, |n| {
        let (mut bits, mut own) = (Bits(Vec::new()), Vec::new());
        walk(reg, n, id, 0, &mut bits, &mut own).then_some((bits, own))
    });
    for (&n, read) in names.iter().zip(read) {
        let Some((bits, mut own)) = read else {
            out.found.push(("", Bits::empty()));
            continue;
        };
        out.found.push((n, bits));
        if !own.is_empty() {
            own.sort_unstable();
            own.dedup();
            out.own.insert(n, own);
        }
    }
    out
}

/// What `resolve_tags` found: each tag's members, and the plugins' items among them.
struct Resolved {
    found: Vec<(&'static str, Bits)>,
    own: HashMap<&'static str, Vec<String>>,
}

/// Blocks plugins add are in the tags that say how they are mined (their tool's, and the
/// ones a vanilla block of the same tool material is in), plants in the one of what water
/// washes away, stairs, doors and the like in all other ones of the vanilla block they behave
/// as (as leaves and saplings are in those of the oak's), and the rest in no other. (Tall plants
/// are in no other either: whether bees love them is for their plugin to say.)
fn add_plugin_blocks(block: &mut [(&'static str, Bits)]) {
    let r = super::blocks::registry();
    let witness = |name: &str| r.block(name).map(|b| r.block_index(b.default));
    for (k, (c, _, _)) in r.custom().enumerate() {
        let needs = tier_witness(c.tier).and_then(witness);
        let of_oak = if c.decays { Some("oak_leaves") } else { c.sapling.is_some().then_some("oak_sapling") };
        let tall = c.body().shape == super::blocks::Shape::TallPlant;
        let kin = r.kin_of((r.vanilla_blocks + k) as u16).filter(|_| !tall).or_else(|| witness(of_oak?));
        for (name, bits) in block.iter_mut() {
            let tool = name.strip_prefix("mineable/").is_some_and(|t| c.tool == Some(t));
            let of_tier = name.starts_with("needs_") || name.starts_with("incorrect_for_");
            let tier = of_tier && needs.is_some_and(|w| bits.contains(w));
            let light = matches!(c.body().shape, super::blocks::Shape::Thin | super::blocks::Shape::Torch);
            let washed = (c.plant.is_some() || light) && *name == "washed_away_by_fluids";
            let kind = !of_tier && !name.starts_with("mineable/") && kin.is_some_and(|kin| bits.contains(kin));
            let climbs = c.body().climbs && *name == "climbable";
            if tool || tier || washed || kind || climbs {
                bits.set(r.vanilla_blocks + k);
            }
        }
    }
}

impl Tags {
    fn new(block: Vec<(&'static str, Bits)>, item: Vec<(&'static str, Bits)>) -> Tags {
        let index = |v: &[(&'static str, Bits)]| {
            let mut m = FxHashMap::default();
            for (i, (k, _)) in v.iter().enumerate().filter(|(_, (k, _))| !k.is_empty()) {
                m.entry(*k).or_insert(i);
            }
            m
        };
        let (block_ix, item_ix) = (index(&block), index(&item));
        Tags { block, item, block_ix, item_ix, own: HashMap::new() }
    }
}

/// Vanilla's block and item tags (resolved when the tables were generated).
fn vanilla_tags() -> &'static Tags {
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
        add_plugin_blocks(&mut block);
        Tags::new(block, item)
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

/// The class of the boards plugins hang on walls, which no block of the game's is of.
pub const PANEL: &str = "PanelBlock";

/// That of plugins' torches, each of which is both of vanilla's: one that stands and one on a wall.
pub const TORCH: &str = "StandingOrWallTorchBlock";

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
        // Blocks plugins add: their template's row, with their own blast resistance and loot
        // (and stairs, doors, rails and the like with the class of vanilla's, a sheet on the ground
        // with that of a carpet, and a board on a wall and a torch with ones of their own).
        let reg = super::blocks::registry();
        for (k, (c, _, template)) in reg.custom().enumerate() {
            let t = &rows[template as usize];
            let class = match reg.kin_of((reg.vanilla_blocks + k) as u16) {
                Some(kin) => rows[kin as usize].class,
                None if c.body().shape == super::blocks::Shape::Thin => "CarpetBlock",
                None if c.body().shape == super::blocks::Shape::Panel => PANEL,
                None if c.body().shape == super::blocks::Shape::Torch => TORCH,
                None => t.class,
            };
            let row = BlockExtra { blast_resistance: c.blast_resistance.unwrap_or(t.blast_resistance), loot: c.loot, class, ..*t };
            rows.push(row);
        }
        rows
    })[block as usize]
}

// ---------- data pack ----------

/// A vanilla data-pack file by path without extension, e.g. "loot_table/blocks/stone".
/// The data pack comes from Mojang's server jar on first start (see `crate::vanilla`).
pub fn datapack_json(path: &str) -> Option<serde_json::Value> {
    {
        let o = overlay().read();
        if !o.is_empty() {
            if let Some(v) = o.get(path) {
                return v.as_deref().cloned();
            }
        }
    }
    if hidden(path) {
        return None;
    }
    // (The tags in the overlay are all there are, once there has been one.)
    if !(path.starts_with("tags/") && OVERLAY_HAS_TAGS.load(std::sync::atomic::Ordering::Acquire)) {
        if let Some(v) = super::start_files::get(path) {
            return v.map(|v| (**v).clone());
        }
        if let Some(v) = super::start_files::early_tag(path) {
            return v.map(|v| (*v).clone());
        }
    }
    serde_json::from_slice(&crate::vanilla::datapack().get(path)?).ok()
}

/// Files of the enabled data packs that change what `datapack_json` returns (the merged
/// tags), by path: "tags/block/logs", and with its namespace for another one,
/// "tags/block/ns:path". None: the packs left that file out (a tag that failed to load).
pub type Overlay = HashMap<String, Option<std::sync::Arc<serde_json::Value>>>;

/// Whether the data packs' tags have been read since the start: from then on the overlay
/// has them, and a pack that was switched off leaves none behind.
static OVERLAY_HAS_TAGS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What the overlay says is not there of vanilla's own files: an entry "-recipe/" hides all of
/// them under "recipe/" (the vanilla data pack is switched off, `/datapack disable vanilla`), and
/// one without contents that file (a pack takes it away).
static HIDDEN: parking_lot::RwLock<(Vec<String>, FxHashSet<String>)> = parking_lot::RwLock::new((Vec::new(), FxHashSet::with_hasher(rustc_hash::FxBuildHasher)));

static ANY_HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether one of vanilla's files is not there now, as its pack is switched off or another
/// pack takes it away.
pub fn hidden(path: &str) -> bool {
    let of_overlay = |(all, one): &(Vec<String>, FxHashSet<String>)| one.contains(path) || all.iter().any(|p| path.starts_with(p.as_str()));
    ANY_HIDDEN.load(std::sync::atomic::Ordering::Acquire) && of_overlay(&HIDDEN.read()) || super::start_files::gone(path)
}

/// How many times the tags were changed.
static OVERLAY_LOAD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A number that is another one after every (re)load that changed the data packs' tags.
pub fn overlay_load() -> u64 {
    OVERLAY_LOAD.load(std::sync::atomic::Ordering::Acquire)
}

fn overlay() -> &'static parking_lot::RwLock<Overlay> {
    static O: OnceLock<parking_lot::RwLock<Overlay>> = OnceLock::new();
    O.get_or_init(Default::default)
}

/// Whether these are the files in the overlay already.
pub fn datapack_overlay_is(files: &Overlay) -> bool {
    OVERLAY_HAS_TAGS.load(std::sync::atomic::Ordering::Acquire) && *overlay().read() == *files
}

/// The data packs' files as they are now.
pub fn datapack_overlay() -> Overlay {
    overlay().read().clone()
}

/// The paths the data packs' files take, without their contents.
pub fn datapack_overlay_keys() -> Overlay {
    overlay().read().keys().map(|k| (k.clone(), None)).collect()
}

/// Replace the data packs' files (the commands' pack loader calls this on every reload that
/// changes them), returning the ones they replace. `tags_changed` is to follow.
pub fn replace_datapack_overlay(files: Overlay) -> Overlay {
    if !OVERLAY_HAS_TAGS.swap(true, std::sync::atomic::Ordering::AcqRel) {
        super::start_files::install_tags(Default::default());
    }
    let off: Vec<String> = files.keys().filter_map(|k| k.strip_prefix('-')).map(str::to_string).collect();
    let one: FxHashSet<String> = files.iter().filter(|(k, v)| v.is_none() && !k.starts_with('-') && !k.starts_with("tags/")).map(|(k, _)| k.clone()).collect();
    ANY_HIDDEN.store(!off.is_empty() || !one.is_empty(), std::sync::atomic::Ordering::Release);
    *HIDDEN.write() = (off, one);
    std::mem::replace(&mut *overlay().write(), files)
}

/// Paths of data-pack files under a folder, e.g. "recipe/", in no order: vanilla's, and what
/// the packs add to the registries that are read once.
pub fn datapack_list(prefix: &str) -> impl Iterator<Item = &'static str> + '_ {
    crate::vanilla::datapack().names().filter(move |k| k.starts_with(prefix) && !hidden(k)).chain(super::start_files::added(prefix))
}

/// The ids of the tags a registry has now, sorted.
pub fn tag_ids(reg: &str) -> Vec<String> {
    let prefix = format!("tags/{reg}/");
    let o = overlay().read();
    let packs = o.iter().filter(|(_, v)| v.is_some()).map(|(k, _)| k.as_str());
    let named = |p: &str| p.strip_prefix(&prefix).map(|n| if n.contains(':') { n.to_string() } else { format!("minecraft:{n}") });
    let mut out: Vec<String> = packs.filter_map(named).collect();
    out.extend(datapack_list(&prefix).filter(|p| !o.contains_key(*p)).filter_map(named));
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tags rebuilt from the data pack JSON match the ones resolved when the tables were made.
    #[test]
    fn tags_rebuilt_from_json_match_the_tables() {
        let base = vanilla_tags();
        let r = super::super::blocks::registry();
        let names: Vec<&'static str> = base.block.iter().map(|(k, _)| *k).collect();
        let mut block = resolve_tags("block", &names, &|n| r.block(n).map(|b| r.block_index(b.default) as usize)).found;
        add_plugin_blocks(&mut block);
        assert_eq!(block.len(), base.block.len());
        for ((n, a), (_, b)) in block.iter().zip(&base.block) {
            let len = a.0.len().max(b.0.len());
            let pad = |v: &Vec<u64>| (0..len).map(|i| v.get(i).copied().unwrap_or(0)).collect::<Vec<_>>();
            assert_eq!(pad(&a.0), pad(&b.0), "block tag {n}");
        }
        let names: Vec<&'static str> = base.item.iter().map(|(k, _)| *k).collect();
        let item = resolve_tags("item", &names, &|n| item_id(n).map(|i| i as usize)).found;
        assert_eq!(item.len(), base.item.len());
        for ((n, a), (_, b)) in item.iter().zip(&base.item) {
            let len = a.0.len().max(b.0.len());
            let pad = |v: &Vec<u64>| (0..len).map(|i| v.get(i).copied().unwrap_or(0)).collect::<Vec<_>>();
            assert_eq!(pad(&a.0), pad(&b.0), "item tag {n}");
        }
    }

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
