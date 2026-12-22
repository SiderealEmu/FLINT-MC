//! Loot tables (vanilla 26.x data-pack format), evaluated straight from the embedded JSON.
//!
//! Tables are parsed on first use and cached. Block breaking is rare next to everything
//! else a server does, so evaluating the JSON tree directly is cheap enough and keeps the
//! exact vanilla semantics in one readable place.

use super::enchant;
use super::item::ItemStack;
use super::sequences::{Sequence, Sequences};
use crate::data::{blocks, items};
use crate::nbt::{Compound, Tag};
use parking_lot::Mutex;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// What a loot roll knows about its situation.
#[derive(Default)]
pub struct Ctx<'a> {
    pub tool: Option<&'a ItemStack>,
    pub block_state: Option<u16>,
    /// Set when the loot comes from an explosion (blocks then may not survive).
    pub explosion_radius: Option<f32>,
    pub killed_by_player: bool,
    /// Looting level of the killer's weapon, for entity loot.
    pub looting: u8,
    /// Where the loot is generated (chest loot: exploration maps search from here).
    pub origin: Option<[f64; 3]>,
    /// The broken block's block entity (vanilla form), for `copy_components`.
    pub block_entity: Option<&'a Compound>,
    /// The entity the table is about ("this"), for `entity_properties` conditions.
    pub this: Option<&'a This>,
    /// The entity that killed it ("attacker": creepers drop music discs to skeletons).
    pub attacker: Option<&'a This>,
    /// The entity that hit it ("direct_attacker"): the attacker itself, or its arrow.
    pub direct: Option<&'a This>,
    /// The kind of damage it died of.
    pub damage: Option<super::DamageKind>,
    /// Makes an explorer map (`exploration_map`): a new map id and the structure it points
    /// at, or None when nothing was found. Without it explorer maps stay blank.
    pub explore: Option<&'a dyn Fn(&ExploreMap) -> Option<(i32, [i32; 3])>>,
    /// The roll's luck (`LootParams.luck`; fishing: luck of the sea plus the player's luck).
    /// Entries weigh `weight + quality * luck`.
    pub luck: f32,
    /// The biome at the origin (`location_check` tests only biomes).
    pub biome: Option<&'a str>,
    /// `ADDITIONAL_COST_COMPONENT_ALLOWED` (villager trades): enchanting functions that ask
    /// for it put an `additional_trade_cost` on the item, which raises the trade's price.
    pub additional_cost: bool,
    /// Give the empty stacks too (a count of nothing, something discarded), which take up a
    /// slot in `/loot replace`.
    pub keep_empty: bool,
    /// Where the chances come from (`LootContext.getRandom`).
    pub random: Rand,
}

/// A roll's dice: a chest's own seed (`LootTableSeed`), the world's random sequence for the
/// table, or plain chance. The first two give the same loot as vanilla for the same seed: the
/// draws are made in vanilla's order.
#[derive(Default)]
pub struct Rand {
    /// Each table rolled takes the sequence it names from here.
    world: Option<Arc<Sequences>>,
    from: RefCell<Source>,
}

#[derive(Default)]
enum Source {
    #[default]
    Chance,
    Seed(enchant::JavaRandom),
    Sequence(Sequence),
}

impl Rand {
    /// `withOptionalRandomSeed`: 0 means no seed.
    pub fn seeded(seed: i64) -> Rand {
        Rand { world: None, from: RefCell::new(if seed == 0 { Source::Chance } else { Source::Seed(enchant::JavaRandom::new(seed)) }) }
    }

    /// The world's random sequences.
    pub fn world(world: Arc<Sequences>) -> Rand {
        Rand { world: Some(world), from: RefCell::default() }
    }

    /// `LootContext.Builder.create(randomSequence)`: a new roll of a table (or a trade set)
    /// draws from the sequence it names, or from plain chance if it names none.
    pub fn begin(&self, table: &Value) {
        if let Some(w) = &self.world {
            *self.from.borrow_mut() = table["random_sequence"].as_str().map_or(Source::Chance, |id| Source::Sequence(w.get(id)));
        }
    }

    /// Draw from whatever generator there is, None for plain chance.
    fn draw<T>(&self, f: impl FnOnce(&mut dyn enchant::Draw) -> T) -> Option<T> {
        match &mut *self.from.borrow_mut() {
            Source::Chance => None,
            Source::Seed(r) => Some(f(r)),
            Source::Sequence(s) => Some(f(&mut *s.lock())),
        }
    }

    /// 0 to `bound` - 1.
    pub fn below(&self, bound: usize) -> usize {
        self.draw(|r| r.below(bound as i32) as usize).unwrap_or_else(|| fastrand::usize(..bound.max(1)))
    }

    /// `Mth.nextInt`: both ends included.
    fn between(&self, lo: i32, hi: i32) -> i32 {
        if lo >= hi { lo } else { lo + self.below((hi as i64 - lo as i64 + 1) as usize) as i32 }
    }

    fn f32(&self) -> f32 {
        self.draw(|r| r.float()).unwrap_or_else(fastrand::f32)
    }

    fn bool(&self) -> bool {
        self.draw(|r| r.flip()).unwrap_or_else(fastrand::bool)
    }

    /// `Util.shuffle`.
    fn shuffle<T>(&self, list: &mut [T]) {
        for i in (1..list.len()).rev() {
            list.swap(i, self.below(i + 1));
        }
    }
}

/// What an `exploration_map` function asks for (vanilla `ExplorationMapFunction`).
pub struct ExploreMap<'a> {
    /// A structure tag ("#minecraft:on_treasure_maps") or one structure.
    pub destination: &'a str,
    pub zoom: u8,
    /// In chunks (spread placements: rings of the placement's spacing).
    pub radius: i32,
    /// Skip structures a map already points at, and claim the one found.
    pub skip_known: bool,
    pub origin: [f64; 3],
}

/// What `entity_properties` conditions can test about the "this" entity.
#[derive(Default, Debug)]
pub struct This {
    /// Data components it exposes, without `minecraft:` (`sheep/color` -> `white`,
    /// `chicken/variant` -> `warm`).
    pub components: Vec<(String, String)>,
    /// `type_specific/sheep`: sheared.
    pub sheared: Option<bool>,
    pub on_fire: bool,
    pub baby: bool,
    /// The type of what it rides.
    pub vehicle: Option<u16>,
    /// What it holds, for an attacker: only its Looting and what cooks the loot are known.
    pub mainhand: Option<ItemStack>,
    /// `type_specific/fishing_hook`: whether the bobber fishes in open water.
    pub open_water: Option<bool>,
    /// Its entity type (`minecraft:entity_type`).
    pub entity_type: Option<u16>,
    /// `type_specific/cube_mob`: a slime's or magma cube's size.
    pub cube_size: Option<i32>,
    /// `type_specific/raider`: whether it is in or near a raid, and whether it is a
    /// captain (a patrol leader wearing the ominous banner).
    pub raider: Option<(bool, bool)>,
}

/// `minecraft:entity_type` of an entity predicate: a type, a #tag or a list of types.
fn entity_type_matches(ty: u16, v: &Value) -> bool {
    use crate::game::mob::types;
    let one = |s: &str| match s.strip_prefix('#') {
        Some(tag) => types::is(ty, tag),
        None => types::by_name(s) == Some(ty),
    };
    match v {
        Value::String(s) => one(s),
        Value::Array(a) => a.iter().any(|x| x.as_str().is_some_and(one)),
        _ => false,
    }
}

/// An entity predicate against the "this" entity. Parts it cannot test fail.
fn this_matches(t: &This, p: &Value) -> bool {
    let Value::Object(m) = p else { return true };
    m.iter().all(|(k, v)| match strip(k) {
        "components" => v.as_object().is_some_and(|o| {
            o.iter().all(|(ck, cv)| {
                let ck = strip(ck);
                cv.as_str().is_some_and(|want| t.components.iter().any(|(n, val)| n == ck && strip(val) == strip(want)))
            })
        }),
        "entity_type" => t.entity_type.is_some_and(|ty| entity_type_matches(ty, v)),
        // Component predicates (`DataComponentPredicate`): for the variant components, one
        // id or a list of the ids allowed.
        "predicates" => v.as_object().is_some_and(|o| {
            o.iter().all(|(ck, cv)| {
                let ck = strip(ck);
                let Some(have) = t.components.iter().find(|(n, _)| n == ck).map(|(_, val)| strip(val)) else { return false };
                match cv {
                    Value::String(want) => strip(want) == have,
                    Value::Array(l) => l.iter().filter_map(|x| x.as_str()).any(|want| strip(want) == have),
                    _ => false,
                }
            })
        }),
        "type_specific/sheep" => v["sheared"].as_bool().is_none_or(|s| t.sheared == Some(s)),
        "type_specific/fishing_hook" => v["in_open_water"].as_bool().is_none_or(|w| t.open_water == Some(w)),
        "type_specific/cube_mob" => t.cube_size.is_some_and(|s| range_ok(s as f64, &v["size"])),
        // `RaiderPredicate`: both default to false.
        "type_specific/raider" => t.raider.is_some_and(|(has_raid, captain)| {
            v["has_raid"].as_bool().unwrap_or(false) == has_raid && v["is_captain"].as_bool().unwrap_or(false) == captain
        }),
        "flags" => v.as_object().is_some_and(|o| {
            o.iter().all(|(f, want)| match f.as_str() {
                "is_on_fire" => want.as_bool() == Some(t.on_fire),
                "is_baby" => want.as_bool() == Some(t.baby),
                _ => false,
            })
        }),
        "vehicle" => t.vehicle.is_some_and(|ty| this_matches(&This { entity_type: Some(ty), ..Default::default() }, v)),
        "equipment" => v.as_object().is_some_and(|o| o.iter().all(|(s, p)| s == "mainhand" && t.mainhand.as_ref().is_some_and(|i| item_matches(i, p)))),
        _ => false,
    })
}

fn cache() -> &'static Mutex<HashMap<String, Option<Arc<Value>>>> {
    static C: OnceLock<Mutex<HashMap<String, Option<Arc<Value>>>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The data-pack folders whose files are kept here.
pub const PACK_DIRS: [&str; 2] = ["loot_table", "item_modifier"];

/// What the enabled data packs hold in those folders (checked by the commands' pack loader,
/// which installs nothing when a file is broken). A pack's table replaces vanilla's.
fn packs() -> &'static parking_lot::RwLock<PackFiles> {
    static P: OnceLock<parking_lot::RwLock<PackFiles>> = OnceLock::new();
    P.get_or_init(Default::default)
}

/// The data packs' loot tables and item modifiers: "loot_table/ns:name" -> JSON.
pub type PackFiles = HashMap<String, Option<Arc<Value>>>;

/// Replace the data packs' loot tables and item modifiers (at startup and on `/reload`),
/// returning the ones they replace.
pub fn replace_pack_files(files: PackFiles) -> PackFiles {
    std::mem::replace(&mut *packs().write(), files)
}

/// Every id of a kind ("loot_table", "item_modifier"): vanilla's and the data packs', sorted.
pub fn ids(kind: &str) -> Vec<String> {
    let prefix = format!("{kind}/");
    let mut out: Vec<String> = items::datapack_list(&prefix).filter_map(|p| p.strip_prefix(&prefix)).map(|n| format!("minecraft:{}", n.strip_suffix(".json").unwrap_or(n))).collect();
    out.extend(packs().read().iter().filter(|(_, v)| v.is_some()).filter_map(|(k, _)| k.strip_prefix(&prefix).map(str::to_string)));
    out.sort();
    out.dedup();
    out
}

/// A data-pack file of any kind ("trade_set", "villager_trade"...), cached like tables.
pub fn json(kind: &str, name: &str) -> Option<Arc<Value>> {
    load(kind, name)
}

/// The ids a registry value names: one id, or every id of a #tag (tags in tags included).
pub fn registry_ids(registry: &str, v: &str) -> Vec<String> {
    registry_set(registry, v)
}

/// A loot condition (one, a list, or a predicate file's id) for this context.
pub fn test_condition(c: &Value, ctx: &Ctx) -> bool {
    condition(c, ctx)
}

/// An int provider (`ContextIntProvider`): a number or a provider object.
pub fn int_value(v: &Value, ctx: &Ctx) -> i32 {
    int_range(v, ctx)
}

/// A float provider (`ContextFloatProvider`).
pub fn float_value(v: &Value, ctx: &Ctx) -> f32 {
    number(v, ctx)
}

/// A loot table, item modifier or predicate as it is used.
pub fn file(kind: &str, name: &str) -> Option<Arc<Value>> {
    load(kind, name)
}

fn load(kind: &str, name: &str) -> Option<Arc<Value>> {
    let file = load_file(kind, name);
    // Plugins may change any loot table (`plugin::loot`).
    if kind == "loot_table" { crate::plugin::loot::apply(name, file) } else { file }
}

fn load_file(kind: &str, name: &str) -> Option<Arc<Value>> {
    {
        let p = packs().read();
        if !p.is_empty() {
            let key = if name.contains(':') { format!("{kind}/{name}") } else { format!("{kind}/minecraft:{name}") };
            if let Some(v) = p.get(&key) {
                return v.clone();
            }
        }
    }
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    if name.contains(':') {
        // Not vanilla's: a plugin's (the loot table of its block), which its content keeps.
        return crate::plugin::content::datapack_json(kind, name);
    }
    let key = format!("{kind}/{name}");
    let mut c = cache().lock();
    c.entry(key.clone()).or_insert_with(|| items::datapack_json(&key).map(Arc::new)).clone()
}

/// Roll a loot table ("blocks/stone", "entities/zombie"...). Unknown tables drop nothing.
pub fn roll(table: &str, ctx: &Ctx) -> Vec<ItemStack> {
    load("loot_table", table).map(|t| roll_json(&t, ctx)).unwrap_or_default()
}

/// Roll a loot table given in its data-pack form (an inline table in a command).
pub fn roll_json(table: &Value, ctx: &Ctx) -> Vec<ItemStack> {
    let mut out = Vec::new();
    ctx.random.begin(table);
    roll_table(table, ctx, &mut |s| split_stack(s, ctx.keep_empty, &mut out), 0);
    out
}

/// `createStackSplitter`: more than fits one stack comes out as several.
fn split_stack(r: Rolled, keep_empty: bool, out: &mut Vec<ItemStack>) {
    if r.stack.is_empty() {
        if keep_empty {
            out.push(r.stack);
        }
        return;
    }
    let max = r.stack.max_stack().max(1) as i32;
    let full = (r.count / max) as usize;
    out.extend(std::iter::repeat_n(r.stack.with_count(max as u8), full));
    if r.count % max > 0 {
        out.push(r.stack.with_count((r.count % max) as u8));
    }
}

/// What a block drops when broken (with `tool`, or by hand).
pub fn block_drops(state: u16, tool: Option<&ItemStack>) -> Vec<ItemStack> {
    block_drops_by(state, tool, None, None, Rand::default())
}

/// What a block drops when an entity breaks it (`this`: the player mining it, the
/// projectile that broke it). Chorus flowers and snow drop only then.
pub fn block_drops_by(state: u16, tool: Option<&ItemStack>, block_entity: Option<&Compound>, this: Option<&This>, random: Rand) -> Vec<ItemStack> {
    let reg = blocks::registry();
    let table = items::block_extra(reg.block_index(state)).loot;
    if table.is_empty() {
        return Vec::new();
    }
    roll(table, &Ctx { tool, block_state: Some(state), block_entity, this, random, ..Default::default() })
}

/// Whether a data-pack file exists ("item_modifier", "loot_table"...).
pub fn exists(kind: &str, name: &str) -> bool {
    load(kind, name).is_some()
}

/// Apply an item modifier (one function, a list of them, or an `item_modifier` id) to one
/// stack, as `/item modify` does. The result may be empty (`discard`).
pub fn modify_stack(modifier: &Value, ctx: &Ctx, stack: ItemStack) -> ItemStack {
    apply_modifiers(modifier, ctx, Rolled::new(stack)).stack
}

/// Vanilla `LootTable.fill`: rolled items go to random empty slots, stacks split up to
/// spread over the free room. `ctx` is the one they were rolled with (its dice go on).
pub fn fill(slots: &mut [ItemStack], rolled: Vec<ItemStack>, ctx: &Ctx) {
    let rand = &ctx.random;
    let mut free: Vec<usize> = (0..slots.len()).filter(|&i| slots[i].is_empty()).collect();
    rand.shuffle(&mut free);
    let (mut items, mut split): (Vec<ItemStack>, Vec<ItemStack>) = rolled.into_iter().filter(|s| !s.is_empty()).partition(|s| s.count <= 1);
    // `shuffleAndSplitItems`: halve random stacks while there are more free slots than items.
    while free.len() > items.len() + split.len() && !split.is_empty() {
        let mut s = split.remove(rand.between(0, split.len() as i32 - 1) as usize);
        let part = s.split(rand.between(1, s.count as i32 / 2) as u8);
        for t in [s, part] {
            if t.count > 1 && rand.bool() {
                split.push(t);
            } else {
                items.push(t);
            }
        }
    }
    items.extend(split);
    rand.shuffle(&mut items);
    for s in items {
        let Some(i) = free.pop() else { break };
        slots[i] = s;
    }
}

/// An item component as a block entity holds it (vanilla `collectImplicitComponents`).
fn block_entity_component(be: &Compound, state: Option<u16>, name: &str) -> Option<Tag> {
    let ty = crate::data::block_entities::of_block(blocks::registry().block_of(state?).name)?;
    super::block_data::component(ty, be, name)
}

/// Where a table, a pool or an entry puts its items, one at a time: each goes through all the
/// modifiers around it before the next is drawn (`LootItemFunction.decorate`).
type Out<'o> = &'o mut dyn FnMut(Rolled);

/// Empty stacks go on like any other: the functions after them still draw their numbers.
fn decorated(v: &Value, ctx: &Ctx, r: Rolled, out: Out) {
    let r = apply_modifiers(&v["modifier"], ctx, r);
    out(apply_modifiers(&v["functions"], ctx, r));
}

/// A stack on its way through the modifiers. There may be none of it on the way: a spider leaves
/// -1 to 1 eyes, and what Looting adds comes on top of that. (Less than none counts as none:
/// `ItemStack.getCount` of an empty stack.) And more of it than one stack holds.
#[derive(Clone, Debug)]
struct Rolled {
    stack: ItemStack,
    count: i32,
}

impl Rolled {
    fn new(stack: ItemStack) -> Self {
        Rolled { count: stack.count as i32, stack }
    }

    fn of(item: u16) -> Self {
        Self::new(ItemStack::new(item, 1))
    }

    fn set(&mut self, count: i32) {
        // (Nothing at all, once discarded, stays nothing.)
        self.count = if self.stack.id == 0 { 0 } else { count.max(0) };
        self.stack.count = self.count.min(255) as u8;
    }
}

fn roll_table(t: &Value, ctx: &Ctx, out: Out, depth: u8) {
    if depth > 8 {
        return;
    }
    for pool in arr(&t["pools"]) {
        if !conditions(pool, ctx) {
            continue;
        }
        // `rolls.getInt`: a uniform count is a whole number in [min, max] (a float draw
        // rounded down would never reach max: a 0-1 pool would never roll).
        let rolls = int_range(&pool["rolls"], ctx) + (number(&pool["bonus_rolls"], ctx) * ctx.luck).floor() as i32;
        for _ in 0..rolls.clamp(0, 64) {
            roll_pool(pool, ctx, &mut |s| decorated(pool, ctx, s, &mut |s| decorated(t, ctx, s, out)), depth);
        }
    }
}

/// An entry that can be picked, with its one item when it is a tag's.
type Cand<'a> = (&'a Value, Option<u16>);

/// One roll of a pool: expand composite entries, then pick one by weight.
fn roll_pool(pool: &Value, ctx: &Ctx, out: Out, depth: u8) {
    let mut cands: Vec<Cand> = Vec::new();
    for e in arr(&pool["entries"]) {
        expand(e, ctx, &mut cands);
    }
    // `LootPoolSingletonContainer.getWeight`: floor(weight + quality * luck); entries that
    // weigh nothing drop out.
    let weight = |e: &Value| (e["weight"].as_f64().unwrap_or(1.0) as i32 as f32 + e["quality"].as_f64().unwrap_or(0.0) as i32 as f32 * ctx.luck).floor().max(0.0) as usize;
    cands.retain(|c| weight(c.0) > 0);
    let pick = match cands[..] {
        [] => return,
        [one] => one,
        _ => {
            let mut r = ctx.random.below(cands.iter().map(|c| weight(c.0)).sum());
            let mut chosen = cands[0];
            for &c in &cands {
                let w = weight(c.0);
                if r < w {
                    chosen = c;
                    break;
                }
                r -= w;
            }
            chosen
        }
    };
    let e = pick.0;
    let out = &mut |r: Rolled| decorated(e, ctx, r, out);
    match pick.1 {
        Some(item) => out(Rolled::of(item)),
        None => produce(e, ctx, out, depth),
    }
}

/// Vanilla `LootPoolEntryContainer.expand`: returns false when the entry's conditions fail.
fn expand<'a>(e: &'a Value, ctx: &Ctx, cands: &mut Vec<Cand<'a>>) -> bool {
    if !conditions(e, ctx) {
        return false;
    }
    match strip(e["type"].as_str().unwrap_or("")) {
        "alternatives" => {
            for c in arr(&e["children"]) {
                if expand(c, ctx, cands) {
                    return true;
                }
            }
            false
        }
        "group" => {
            for c in arr(&e["children"]) {
                expand(c, ctx, cands);
            }
            true
        }
        "sequence" => {
            for c in arr(&e["children"]) {
                if !expand(c, ctx, cands) {
                    return false;
                }
            }
            true
        }
        "tag" if e["expand"].as_bool() == Some(true) => {
            // Each item in the tag is a candidate of its own, with the entry's weight.
            cands.extend(tag_members(e).into_iter().map(|i| (e, Some(i))));
            true
        }
        _ => {
            cands.push((e, None));
            true
        }
    }
}

/// The items of a tag entry. 26.x names the tag under "items"
/// ("#minecraft:creeper_drop_music_discs").
fn tag_members(e: &Value) -> Vec<u16> {
    let tag = e["name"].as_str().or_else(|| e["items"].as_str()).unwrap_or("");
    let tag = tag.strip_prefix('#').unwrap_or(tag);
    (0..items::ITEMS.len() as u16).filter(|&i| item_in_tag(i, tag)).collect()
}

fn produce(e: &Value, ctx: &Ctx, out: Out, depth: u8) {
    match strip(e["type"].as_str().unwrap_or("")) {
        "item" => {
            if let Some(id) = e["name"].as_str().and_then(items::item_id) {
                out(Rolled::of(id));
            }
        }
        // `value` is a holder set: one table (an id or inline), or a list of them, each rolled.
        "loot_table" => {
            let one = |v: &Value, out: Out| match v {
                Value::String(name) => {
                    if let Some(t) = load("loot_table", name) {
                        roll_table(&t, ctx, out, depth + 1);
                    }
                }
                inline @ Value::Object(_) => roll_table(inline, ctx, out, depth + 1),
                _ => {}
            };
            match &e["value"] {
                Value::Array(list) => list.iter().for_each(|v| one(v, out)),
                v => one(v, out),
            }
        }
        "tag" => tag_members(e).into_iter().for_each(|i| out(Rolled::of(i))),
        // A cracked decorated pot drops its sherds (vanilla `DecoratedPotBlock.getDrops`:
        // left, back, front, right; sides without one drop nothing).
        "dynamic" if strip(e["name"].as_str().unwrap_or("")) == "sherds" => {
            if let Some(Tag::Compound(s)) = ctx.block_entity.and_then(|be| be.get("sherds")) {
                for side in ["left", "back", "front", "right"] {
                    match s.get(side) {
                        Some(Tag::String(id)) => items::item_id(id).into_iter().for_each(|i| out(Rolled::of(i))),
                        Some(Tag::Compound(c)) => out(Rolled::new(ItemStack::from_nbt(c))),
                        _ => {}
                    }
                }
            }
        }
        _ => {} // empty, other dynamic drops (shulker contents go through copy_components)
    }
}

// ---------- conditions ----------

/// The entry's `condition` (one or a list) / `conditions` all hold.
fn conditions(v: &Value, ctx: &Ctx) -> bool {
    [&v["condition"], &v["conditions"]].into_iter().all(|c| match c {
        Value::Null => true,
        Value::Array(l) => l.iter().all(|c| condition(c, ctx)),
        c => condition(c, ctx),
    })
}

fn condition(c: &Value, ctx: &Ctx) -> bool {
    let c = match c {
        // A reference to a predicate file, e.g. "minecraft:tool/can_silk_touch".
        Value::String(name) => return load("predicate", name).is_some_and(|p| condition(&p, ctx)),
        Value::Array(l) => return l.iter().all(|c| condition(c, ctx)),
        c => c,
    };
    let ty = c["type"].as_str().or(c["condition"].as_str()).unwrap_or("");
    match strip(ty) {
        "survives_explosion" => ctx.explosion_radius.is_none_or(|r| ctx.random.f32() <= 1.0 / r.max(1.0)),
        "match_block" | "block_state_property" => {
            let Some(state) = ctx.block_state else { return false };
            let reg = blocks::registry();
            let block = reg.block_index(state);
            let names = &c["blocks"];
            let name_ok = match names {
                Value::Null => c["block"].as_str().is_none_or(|b| block_is(block, b)),
                Value::String(s) => block_is(block, s),
                Value::Array(l) => l.iter().filter_map(|b| b.as_str()).any(|b| block_is(block, b)),
                _ => false,
            };
            name_ok && state_matches(state, &c["state"]) && state_matches(state, &c["properties"])
        }
        "match_tool" => tool_matches(ctx.tool, &c["predicate"]),
        "any_of" | "alternative" => arr(&c["terms"]).iter().any(|t| condition(t, ctx)),
        "all_of" => arr(&c["terms"]).iter().all(|t| condition(t, ctx)),
        "inverted" => !condition(&c["term"], ctx),
        "table_bonus" => {
            let lvl = ctx.tool.map_or(0, |t| t.enchantment(strip(c["enchantment"].as_str().unwrap_or("")))) as usize;
            let ch = arr(&c["chances"]);
            let p = ch.get(lvl.min(ch.len().saturating_sub(1))).and_then(|v| v.as_f64()).unwrap_or(0.0);
            ctx.random.f32() < p as f32
        }
        "random_chance" => {
            // The chance is worked out before the draw.
            let p = number(&c["chance"], ctx);
            ctx.random.f32() < p
        }
        "random_chance_with_enchanted_bonus" => {
            let lvl = ctx.looting as f32;
            let p = if lvl > 0.0 { level_based(&c["enchanted_chance"], lvl) } else { number(&c["unenchanted_chance"], ctx) };
            ctx.random.f32() < p
        }
        "killed_by_player" => ctx.killed_by_player,
        // Only a biome test is known here (fishing's bamboo in jungles); other parts fail.
        "location_check" => {
            let p = &c["predicate"];
            let biome = ctx.biome.map(strip);
            biome.is_some_and(|b| {
                p.as_object().is_some_and(|o| o.keys().all(|k| k == "biomes"))
                    && match &p["biomes"] {
                        Value::String(s) => registry_set("worldgen/biome", s).iter().any(|n| n == b),
                        Value::Array(l) => l.iter().filter_map(|v| v.as_str()).any(|s| strip(s) == b),
                        _ => false,
                    }
            })
        }
        "entity_properties" => match strip(c["entity"].as_str().unwrap_or("")) {
            "this" => ctx.this.is_some_and(|t| this_matches(t, &c["predicate"])),
            "attacker" => ctx.attacker.is_some_and(|t| this_matches(t, &c["predicate"])),
            "direct_attacker" => ctx.direct.is_some_and(|t| this_matches(t, &c["predicate"])),
            _ => false,
        },
        // `DamageSourcePredicate`; without a damage source it fails.
        "damage_source_properties" => {
            let Some(kind) = ctx.damage else { return false };
            c["predicate"].as_object().is_none_or(|p| {
                p.iter().all(|(k, v)| match strip(k) {
                    "source_entity" => ctx.attacker.is_some_and(|t| this_matches(t, v)),
                    "direct_entity" => ctx.direct.is_some_and(|t| this_matches(t, v)),
                    "tags" => arr(v).iter().all(|t| {
                        let kinds = registry_set("damage_type", &format!("#{}", t["id"].as_str().unwrap_or("").trim_start_matches('#')));
                        kinds.iter().any(|n| n == kind.name()) == t["expected"].as_bool().unwrap_or(true)
                    }),
                    _ => false,
                })
            })
        }
        "value_check" => {
            let v = number(&c["value"], ctx);
            range_ok(v as f64, &c["range"])
        }
        // Entity, damage, location, weather and time checks need a world context the block
        // and entity drop paths do not provide yet; they fail closed like a missing entity.
        _ => false,
    }
}

fn block_is(block: u16, name: &str) -> bool {
    if let Some(tag) = name.strip_prefix('#') {
        return items::tags().block(tag).is_some_and(|b| b.contains(block));
    }
    let reg = blocks::registry();
    reg.block(name).is_some_and(|b| reg.block_index(b.default) == block)
}

fn item_in_tag(item: u16, tag: &str) -> bool {
    items::tags().item(tag).is_some_and(|b| b.contains(item))
}

fn item_is(item: u16, name: &str) -> bool {
    match name.strip_prefix('#') {
        Some(tag) => item_in_tag(item, tag),
        None => items::item_id(name) == Some(item),
    }
}

fn state_matches(state: u16, props: &Value) -> bool {
    let Value::Object(m) = props else { return true };
    let reg = blocks::registry();
    m.iter().all(|(k, want)| {
        let Some(have) = reg.prop(state, k) else { return false };
        match want {
            Value::String(s) => have == s,
            Value::Number(n) => have == n.to_string(),
            Value::Bool(b) => have == b.to_string(),
            Value::Object(_) => have.parse::<f64>().is_ok_and(|v| range_ok(v, want)),
            _ => false,
        }
    })
}

fn tool_matches(tool: Option<&ItemStack>, p: &Value) -> bool {
    let Some(t) = tool.filter(|t| !t.is_empty()) else { return false };
    let items_ok = match &p["items"] {
        Value::Null => true,
        Value::String(s) => item_is(t.id, s),
        Value::Array(l) => l.iter().filter_map(|v| v.as_str()).any(|s| item_is(t.id, s)),
        _ => false,
    };
    if !items_ok || !range_ok(t.count as f64, &p["count"]) {
        return false;
    }
    for key in ["minecraft:enchantments", "minecraft:stored_enchantments"] {
        let preds = arr(&p["predicates"][key]);
        if preds.is_empty() {
            continue;
        }
        // `EnchantmentsPredicate`: each entry must match an enchantment in that component
        // (an entry naming none matches any enchantment at the levels asked for).
        let have = enchant::read(t, strip(key));
        for want in preds {
            let mut names: Vec<String> = Vec::new();
            for n in match &want["enchantments"] {
                Value::String(s) => vec![s.as_str()],
                Value::Array(l) => l.iter().filter_map(|v| v.as_str()).collect(),
                _ => vec![],
            } {
                names.extend(registry_set("enchantment", n));
            }
            let all = enchant::all();
            let ok = have.iter().any(|&(id, lvl)| (names.is_empty() || names.iter().any(|n| n == all[id as usize].key)) && range_ok(lvl as f64, &want["levels"]));
            if !ok {
                return false;
            }
        }
    }
    true
}

fn range_ok(v: f64, r: &Value) -> bool {
    match r {
        Value::Null => true,
        Value::Number(n) => n.as_f64() == Some(v),
        Value::Object(m) => m.get("min").and_then(|x| x.as_f64()).is_none_or(|mn| v >= mn) && m.get("max").and_then(|x| x.as_f64()).is_none_or(|mx| v <= mx),
        _ => true,
    }
}

// ---------- numbers ----------

fn number(v: &Value, ctx: &Ctx) -> f32 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0) as f32,
        Value::Object(m) => {
            let ty = m.get("type").and_then(|t| t.as_str()).map(strip);
            match ty {
                Some("constant") => number(&v["value"], ctx),
                Some("binomial") => {
                    let n = number(&v["n"], ctx).max(0.0) as u32;
                    let p = number(&v["p"], ctx);
                    (0..n.min(1024)).filter(|_| ctx.random.f32() < p).count() as f32
                }
                Some("uniform") | None => {
                    let (lo, hi) = (number(&v["min"], ctx), number(&v["max"], ctx));
                    if hi <= lo { lo } else { ctx.random.f32() * (hi - lo) + lo }
                }
                // `Sum`: the inputs added up (each drawn on its own).
                Some("add") | Some("sum") => arr(&v["inputs"]).iter().map(|i| number(i, ctx)).sum(),
                _ => 0.0,
            }
        }
        _ => 0.0,
    }
}

fn int_range(v: &Value, ctx: &Ctx) -> i32 {
    // Integer providers round uniform draws down to whole numbers within [min, max].
    match v {
        Value::Object(m) if m.get("type").and_then(|t| t.as_str()).map(strip).is_none_or(|t| t == "uniform") && m.contains_key("min") => {
            let (lo, hi) = (number(&v["min"], ctx).round() as i32, number(&v["max"], ctx).round() as i32);
            ctx.random.between(lo, hi)
        }
        _ => number(v, ctx).round() as i32,
    }
}

/// Enchantment level-based value: `{"type":"linear","base":..,"per_level_above_first":..}`.
pub(crate) fn level_based(v: &Value, lvl: f32) -> f32 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0) as f32,
        Value::Object(m) => match m.get("type").and_then(|t| t.as_str()).map(strip) {
            Some("linear") => {
                let base = v["base"].as_f64().unwrap_or(0.0) as f32;
                base + v["per_level_above_first"].as_f64().unwrap_or(0.0) as f32 * (lvl - 1.0)
            }
            _ => 0.0,
        },
        _ => 0.0,
    }
}

// ---------- modifiers (loot functions) ----------

/// One stack through a modifier (one function, a list, or an `item_modifier` id). An empty
/// stack comes out when it is dropped.
fn apply_modifiers(m: &Value, ctx: &Ctx, mut r: Rolled) -> Rolled {
    match m {
        Value::Null => r,
        Value::Array(l) => l.iter().fold(r, |r, f| apply_modifiers(f, ctx, r)),
        Value::String(name) => match load("item_modifier", name) {
            Some(f) => apply_modifiers(&f, ctx, r),
            None => r,
        },
        f => {
            if !conditions(f, ctx) {
                return r;
            }
            let ty = strip(f["type"].as_str().or(f["function"].as_str()).unwrap_or(""));
            if let Some(n) = recount(ty, f, ctx, &r) {
                r.set(n);
                return r;
            }
            match ty {
                "sequence" => apply_modifiers(&f["functions"], ctx, r),
                "filtered" => apply_modifiers(&f[if item_matches(&r.stack, &f["item_filter"]) { "on_pass" } else { "on_fail" }], ctx, r),
                _ => {
                    let was = r.stack.count;
                    if !modify(ty, f, ctx, &mut r.stack) {
                        return Rolled::new(ItemStack::EMPTY);
                    }
                    if r.stack.count != was {
                        r.count = r.stack.count as i32;
                    }
                    r
                }
            }
        }
    }
}

/// The sound a goat horn makes; "ponder" is what a horn has by itself.
pub fn set_horn(s: &mut ItemStack, instrument: &str) {
    if instrument == "ponder_goat_horn" {
        s.remove_component("instrument");
    } else {
        s.set_component("instrument", Tag::String(format!("minecraft:{instrument}")));
    }
}

/// How many there are after a function that only counts; None for the other functions.
fn recount(ty: &str, f: &Value, ctx: &Ctx, r: &Rolled) -> Option<i32> {
    let c = r.count;
    Some(match ty {
        "set_count" => {
            let n = int_range(&f["count"], ctx);
            if f["add"].as_bool() == Some(true) { c + n } else { n }
        }
        "explosion_decay" => match ctx.explosion_radius {
            Some(r) => {
                let p = 1.0 / r.max(1.0);
                (0..c).filter(|_| ctx.random.f32() <= p).count() as i32
            }
            None => c,
        },
        "apply_bonus" => {
            let lvl = ctx.tool.map_or(0, |t| t.enchantment(strip(f["enchantment"].as_str().unwrap_or("")))) as i32;
            match strip(f["formula"].as_str().unwrap_or("")) {
                "ore_drops" => {
                    if lvl > 0 {
                        c * (ctx.random.below(lvl as usize + 2) as i32 - 1).max(0) + c
                    } else {
                        c
                    }
                }
                "uniform_bonus_count" => {
                    let m = f["parameters"]["bonusMultiplier"].as_f64().unwrap_or(1.0) as i32;
                    c + ctx.random.below((m * lvl).max(0) as usize + 1) as i32
                }
                "binomial_with_bonus_count" => {
                    let extra = f["parameters"]["extra"].as_i64().unwrap_or(0) as i32;
                    let p = f["parameters"]["probability"].as_f64().unwrap_or(0.5);
                    c + (0..(lvl + extra).max(0)).filter(|_| ctx.random.f32() < p as f32).count() as i32
                }
                _ => c,
            }
        }
        "limit_count" => {
            let l = &f["limit"];
            let (lo, hi) = match l {
                Value::Number(n) => (0, n.as_i64().unwrap_or(64) as i32),
                _ => (l["min"].as_i64().map_or(0, |v| v as i32), l["max"].as_i64().map_or(i32::MAX, |v| v as i32)),
            };
            c.min(hi).max(lo)
        }
        "enchanted_count_increase" | "looting_enchant" => {
            if ctx.looting == 0 {
                return Some(c);
            }
            let n = c + (number(&f["count"], ctx) * ctx.looting as f32 + 0.5).floor() as i32;
            match f["limit"].as_i64().unwrap_or(0) as i32 {
                0 => n,
                limit => n.min(limit),
            }
        }
        _ => return None,
    })
}

/// Apply one of the other functions to one stack. False drops the stack.
fn modify(ty: &str, f: &Value, ctx: &Ctx, s: &mut ItemStack) -> bool {
    match ty {
        "set_damage" => {
            let max = s.max_damage();
            if max > 0 {
                let frac = number(&f["damage"], ctx);
                let cur = 1.0 - s.damage() as f32 / max as f32;
                let left = if f["add"].as_bool() == Some(true) { cur + frac } else { frac }.clamp(0.0, 1.0);
                s.set_damage(((1.0 - left) * max as f32).floor() as u16);
            }
        }
        "copy_state" => {
            if let Some(state) = ctx.block_state {
                let reg = blocks::registry();
                let mut c = Compound::new();
                for p in arr(&f["properties"]) {
                    if let Some(k) = p.as_str() {
                        if let Some(v) = reg.prop(state, k) {
                            c.insert(k, Tag::String(v.to_string()));
                        }
                    }
                }
                // The statue items stand by themselves: only another pose is noted.
                if c.str("copper_golem_pose") == Some("standing") {
                    c.remove("copper_golem_pose");
                }
                if !c.0.is_empty() {
                    s.set_component("block_state", Tag::Compound(c));
                }
            }
        }
        "copy_components" => {
            if let (Some(be), Some("block_entity")) = (ctx.block_entity, f["source"].as_str()) {
                for n in arr(&f["include"]) {
                    let Some(n) = n.as_str().map(strip) else { continue };
                    if let Some(v) = block_entity_component(be, ctx.block_state, n) {
                        s.set_component(n, v);
                    }
                }
            }
        }
        "enchant_randomly" => enchant_randomly(f, ctx, s),
        "enchant_with_levels" => {
            // `EnchantmentHelper.enchantItem` with the options (all enchantments if none).
            let cost = int_range(&f["levels"], ctx);
            let cost_component = f["include_additional_cost_component"].as_bool() == Some(true) && ctx.additional_cost;
            let pool = enchantment_set(&f["options"]);
            let drawn = ctx.random.draw(|rng| enchant::select(rng, s, cost, &pool));
            let chosen = drawn.unwrap_or_else(|| enchant::select(&mut enchant::JavaRandom::new(fastrand::i64(..)), s, cost, &pool));
            book_to_enchanted(s);
            let comp = enchant::component_of(s);
            let mut list = enchant::read(s, comp);
            for (id, lvl) in chosen {
                enchant::upgrade(&mut list, id, lvl);
            }
            enchant::write(s, comp, &list);
            if cost_component && !s.is_empty() && cost > 0 {
                s.set_component("additional_trade_cost", Tag::Int(cost));
            }
        }
        "set_random_dyes" => {
            // `DyedItemColor.applyDyes` with random colours (a leatherworker's dyed armour).
            let n = int_range(&f["number_of_dyes"], ctx);
            if n > 0 {
                let dyes: Vec<u8> = (0..n.min(64)).map(|_| ctx.random.below(16) as u8).collect();
                let current = match s.component("dyed_color") {
                    Some(Tag::Int(c)) => Some(*c as u32),
                    Some(Tag::Compound(c)) => c.int("rgb").map(|c| c as u32),
                    _ => None,
                };
                s.count = s.count.min(1);
                s.set_component("dyed_color", Tag::Int(super::recipe::apply_dyes(current, &dyes) as i32));
            }
        }
        "set_random_potion" => {
            let options = registry_set("potion", f["options"].as_str().unwrap_or(""));
            if !options.is_empty() {
                let id = format!("minecraft:{}", options[ctx.random.below(options.len())]);
                match s.component("potion_contents") {
                    Some(Tag::Compound(c)) => {
                        let mut c = c.clone();
                        c.insert("potion", Tag::String(id));
                        s.set_component("potion_contents", Tag::Compound(c));
                    }
                    _ => s.set_component("potion_contents", Tag::String(id)),
                }
            }
        }
        "set_enchantments" => {
            book_to_enchanted(s);
            let comp = enchant::component_of(s);
            let mut list = enchant::read(s, comp);
            let add = f["add"].as_bool() == Some(true);
            for (k, v) in f["enchantments"].as_object().into_iter().flatten() {
                let Some(e) = enchant::by_key(k) else { continue };
                let cur = list.iter().find(|x| x.0 == e.id).map_or(0, |x| x.1);
                let lvl = (if add { cur + int_range(v, ctx) } else { int_range(v, ctx) }).clamp(0, 255);
                list.retain(|x| x.0 != e.id);
                if lvl > 0 {
                    list.push((e.id, lvl));
                }
            }
            enchant::write(s, comp, &list);
        }
        "set_potion" => {
            // `PotionContents.withPotion`: other contents (colour, custom effects) stay.
            let Some(id) = f["id"].as_str() else { return true };
            let id = format!("minecraft:{}", strip(id));
            match s.component("potion_contents") {
                Some(Tag::Compound(c)) => {
                    let mut c = c.clone();
                    c.insert("potion", Tag::String(id));
                    s.set_component("potion_contents", Tag::Compound(c));
                }
                _ => s.set_component("potion_contents", Tag::String(id)),
            }
        }
        "set_name" => {
            if !f["name"].is_null() {
                let target = if f["target"].as_str() == Some("item_name") { "item_name" } else { "custom_name" };
                s.set_component(target, json_tag(&f["name"]));
            }
        }
        "set_components" => {
            for (k, v) in f["components"].as_object().into_iter().flatten() {
                match k.strip_prefix('!') {
                    Some(gone) => s.remove_component(strip(gone)),
                    None => s.set_component(strip(k), json_tag(v)),
                }
            }
        }
        "set_stew_effect" => {
            let effects = arr(&f["effects"]);
            if items::item(s.id).name == "suspicious_stew" && !effects.is_empty() {
                let e = &effects[ctx.random.below(effects.len())];
                let id = format!("minecraft:{}", strip(e["type"].as_str().unwrap_or("")));
                let mut duration = int_range(&e["duration"], ctx);
                if !matches!(strip(&id), "instant_health" | "instant_damage" | "saturation") {
                    duration *= 20;
                }
                let mut list = match s.component("suspicious_stew_effects") {
                    Some(Tag::List(_, l)) => l.clone(),
                    _ => Vec::new(),
                };
                let mut c = Compound::new();
                c.insert("id", Tag::String(id));
                // The usual 160 ticks are not written down.
                if duration != 160 {
                    c.insert("duration", Tag::Int(duration));
                }
                list.push(Tag::Compound(c));
                s.set_component("suspicious_stew_effects", Tag::List(10, list));
            }
        }
        "set_ominous_bottle_amplifier" => {
            let amplifier = int_range(&f["amplifier"], ctx).clamp(0, 4);
            // An ominous bottle has 0 anyway.
            if amplifier > 0 || items::item(s.id).name != "ominous_bottle" {
                s.set_component("ominous_bottle_amplifier", Tag::Int(amplifier));
            }
        }
        "set_instrument" => {
            let options = registry_set("instrument", f["options"].as_str().unwrap_or(""));
            if !options.is_empty() {
                let pick = &options[ctx.random.below(options.len())];
                set_horn(s, pick);
            }
        }
        "furnace_smelt" => {
            // `SmeltItemFunction`: the smelting result, as many as went in (unless told not to).
            // Nothing stays raw, also where Looting makes something of it afterwards.
            if s.is_empty() {
                return true;
            }
            let Some(r) = super::recipe::recipes().cooking(super::recipe::Station::Furnace, s) else { return true };
            if let super::recipe::Kind::Cooking { result, .. } = &super::recipe::recipes().get(r).kind {
                let per = if f["use_input_count"].as_bool() == Some(false) { 1 } else { s.count as u32 };
                let n = (per * result.count as u32).min(result.max_stack() as u32);
                *s = result.with_count(n as u8);
            }
        }
        "discard" => return false,
        // A new map centred on the nearest structure of the destination, with its marker
        // (`MapItemSavedData.addTargetDecoration`). When nothing is found the item stays as
        // it is, and chest tables drop it through `filtered`.
        "exploration_map" => {
            let (Some(origin), Some(explore)) = (ctx.origin, ctx.explore) else { return true };
            let req = ExploreMap {
                destination: f["destination"].as_str().unwrap_or("#minecraft:on_treasure_maps"),
                zoom: f["zoom"].as_u64().unwrap_or(2).min(4) as u8,
                radius: f["search_radius"].as_i64().unwrap_or(50) as i32,
                skip_known: f["skip_existing_chunks"].as_bool().unwrap_or(true),
                origin,
            };
            if let Some((map, at)) = explore(&req) {
                s.set_component("map_id", Tag::Int(map));
                let deco = f["decoration"].as_str().unwrap_or("minecraft:mansion");
                let mut entry = Compound::new();
                entry.insert("type", Tag::String(format!("minecraft:{}", strip(deco))));
                entry.insert("x", Tag::Double(at[0] as f64));
                entry.insert("z", Tag::Double(at[2] as f64));
                entry.insert("rotation", Tag::Float(180.0));
                let mut decos = match s.component("map_decorations") {
                    Some(Tag::Compound(c)) => c.clone(),
                    _ => Compound::new(),
                };
                decos.insert("+", Tag::Compound(entry));
                s.set_component("map_decorations", Tag::Compound(decos));
            }
        }
        _ => {}
    }
    true
}

/// `EnchantRandomlyFunction`: one enchantment from the options (only ones the item takes,
/// unless it is a book), at a random level.
fn enchant_randomly(f: &Value, ctx: &Ctx, s: &mut ItemStack) {
    let book = items::item(s.id).name == "book";
    let check = !book && f["only_compatible"].as_bool() != Some(false);
    let all = enchant::all();
    let pool: Vec<u16> = enchantment_set(&f["options"]).into_iter().filter(|&e| !check || all[e as usize].supports(s.id)).collect();
    if pool.is_empty() {
        return;
    }
    let e = &all[pool[ctx.random.below(pool.len())] as usize];
    let level = ctx.random.between(1, e.max_level as i32);
    book_to_enchanted(s);
    let comp = enchant::component_of(s);
    let mut list = enchant::read(s, comp);
    enchant::upgrade(&mut list, e.id, level);
    enchant::write(s, comp, &list);
    if f["include_additional_cost_component"].as_bool() == Some(true) && ctx.additional_cost {
        s.set_component("additional_trade_cost", Tag::Int(2 + ctx.random.below((5 + level * 10) as usize) as i32 + 3 * level));
    }
}

/// A book about to be enchanted becomes an enchanted book.
fn book_to_enchanted(s: &mut ItemStack) {
    if items::item(s.id).name == "book" {
        if let Some(b) = items::item_id("enchanted_book") {
            s.id = b;
        }
    }
}

/// An enchantment holder set ("#tag", one id, or a list), or every enchantment.
fn enchantment_set(v: &Value) -> Vec<u16> {
    let one = |x: &str| -> Vec<u16> {
        match x.strip_prefix('#') {
            Some(t) => enchant::tag(strip(t)).to_vec(),
            None => enchant::by_key(x).map(|e| vec![e.id]).unwrap_or_default(),
        }
    };
    match v {
        Value::String(x) => one(x),
        Value::Array(l) => l.iter().filter_map(|x| x.as_str()).flat_map(one).collect(),
        _ => (0..enchant::all().len() as u16).collect(),
    }
}

/// Entries of a data-pack registry tag (`#minecraft:regular_goat_horns`) or one entry, as
/// names without the namespace.
pub fn registry_set(registry: &str, v: &str) -> Vec<String> {
    fn into(registry: &str, tag: &str, out: &mut Vec<String>, depth: u8) {
        let Some(j) = items::datapack_json(&format!("tags/{registry}/{tag}")) else { return };
        for e in arr(&j["values"]) {
            let id = e.as_str().or(e["id"].as_str()).unwrap_or("");
            match id.strip_prefix('#') {
                Some(t) if depth < 8 => into(registry, strip(t), out, depth + 1),
                Some(_) => {}
                None if !id.is_empty() && !out.iter().any(|x| x == strip(id)) => out.push(strip(id).to_string()),
                None => {}
            }
        }
    }
    let mut out = Vec::new();
    match v.strip_prefix('#') {
        Some(t) => into(registry, strip(t), &mut out, 0),
        None if !v.is_empty() => out.push(strip(v).to_string()),
        None => {}
    }
    out
}

/// An item predicate's `predicates` part, as far as loot tables use it: which components
/// the item must have (`{"minecraft:map_id": {}}` asks only that it has one).
pub(crate) fn item_matches(s: &ItemStack, p: &Value) -> bool {
    if let Some(c) = p.get("count") {
        if !range_ok(s.count as f64, c) {
            return false;
        }
    }
    if let Some(items_v) = p.get("items") {
        let ok = match items_v {
            Value::String(x) => match x.strip_prefix('#') {
                Some(t) => item_in_tag(s.id, strip(t)),
                None => item_is(s.id, strip(x)),
            },
            Value::Array(l) => l.iter().filter_map(|x| x.as_str()).any(|x| item_is(s.id, strip(x))),
            _ => true,
        };
        if !ok {
            return false;
        }
    }
    for (k, want) in p["predicates"].as_object().into_iter().flatten() {
        if k == "minecraft:enchantments" || k == "minecraft:stored_enchantments" {
            if !tool_matches(Some(s), &serde_json::json!({ "predicates": { k.clone(): want.clone() } })) {
                return false;
            }
        } else if s.component(strip(k)).is_none() {
            return false;
        }
    }
    true
}

/// A data-pack JSON value in NBT form (an item template's components in a trade).
pub(crate) fn json_to_tag(v: &Value) -> Tag {
    json_tag(v)
}

/// A data-pack JSON value in NBT form, as vanilla's codecs would save it (text components,
/// trims and other component values in loot tables).
fn json_tag(v: &Value) -> Tag {
    match v {
        Value::Null => Tag::Byte(0),
        Value::Bool(b) => Tag::Byte(*b as i8),
        Value::Number(n) => match n.as_i64() {
            Some(i) if i32::try_from(i).is_ok() => Tag::Int(i as i32),
            Some(i) => Tag::Long(i),
            None => Tag::Double(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(x) => Tag::String(x.clone()),
        Value::Array(l) => {
            let items: Vec<Tag> = l.iter().map(json_tag).collect();
            let ty = items.first().map_or(0, Tag::id);
            Tag::List(ty, items)
        }
        Value::Object(m) => {
            let mut c = Compound::new();
            for (k, x) in m {
                c.insert(k.as_str(), json_tag(x));
            }
            Tag::Compound(c)
        }
    }
}

fn arr(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], |a| a.as_slice())
}

fn strip(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(name: &str) -> u16 {
        blocks::registry().block(name).unwrap().default
    }
    fn tool(name: &str) -> ItemStack {
        ItemStack::new(items::item_id(name).unwrap(), 1)
    }

    #[test]
    fn block_loot() {
        let stone = block_drops(state("stone"), Some(&tool("wooden_pickaxe")));
        assert_eq!(stone, vec![ItemStack::new(items::item_id("cobblestone").unwrap(), 1)]);
        let ore = block_drops(state("diamond_ore"), Some(&tool("iron_pickaxe")));
        assert_eq!(ore, vec![ItemStack::new(items::item_id("diamond").unwrap(), 1)]);
        // Silk touch keeps the ore block.
        let mut silk = tool("iron_pickaxe");
        let mut e = Compound::new();
        e.insert("minecraft:silk_touch", Tag::Int(1));
        silk.set_component("enchantments", Tag::Compound(e));
        let ore = block_drops(state("diamond_ore"), Some(&silk));
        assert_eq!(ore[0].id, items::item_id("diamond_ore").unwrap());
        // Grown wheat drops wheat plus 1..=4 seeds; young wheat only a seed.
        let reg = blocks::registry();
        let ripe = reg.with_prop(state("wheat"), "age", "7");
        let d = block_drops(ripe, None);
        assert!(d.iter().any(|s| s.id == items::item_id("wheat").unwrap()));
        let young = block_drops(state("wheat"), None);
        assert_eq!(young, vec![ItemStack::new(items::item_id("wheat_seeds").unwrap(), 1)]);
        // Wall torches use the torch table.
        assert_eq!(block_drops(state("wall_torch"), None)[0].id, items::item_id("torch").unwrap());
        // Grass blocks drop dirt; tall grass needs shears or drops seeds sometimes.
        assert_eq!(block_drops(state("grass_block"), None)[0].id, items::item_id("dirt").unwrap());
        assert_eq!(block_drops(state("short_grass"), Some(&tool("shears")))[0].id, items::item_id("short_grass").unwrap());
        // Four candles drop four.
        let c4 = reg.with_prop(state("candle"), "candles", "4");
        assert_eq!(block_drops(c4, None)[0].count, 4);
        // Glass needs silk touch.
        assert!(block_drops(state("glass"), None).is_empty());
    }

    fn name(s: &ItemStack) -> &'static str {
        items::item(s.id).name
    }

    /// The items a chest seed gives in vanilla 26.4.1, slot by slot (asked from its server
    /// with `/setblock barrel{LootTable:..,LootTableSeed:..}`; all 350 tried were the same).
    #[test]
    fn a_chest_seed_gives_vanillas_loot() {
        for (table, seed, want) in [
            ("chests/igloo_chest", 1, "0:wheat*1, 2:rotten_flesh*1, 4:wheat*1, 5:apple*1, 8:apple*1, 9:apple*1, 12:wheat*1, 16:apple*1, 18:wheat*1, 20:golden_apple*1, 22:apple*1"),
            ("chests/simple_dungeon", 8, "1:iron_horse_armor*1, 3:beetroot_seeds*1, 4:gunpowder*1, 8:string*1, 9:beetroot_seeds*1, 11:name_tag*1, 12:gunpowder*2, 13:string*1, 15:gunpowder*2, 17:gunpowder*1, 21:string*2, 23:beetroot_seeds*2"),
            ("chests/end_city_treasure", -77, "6:diamond*1, 7:iron_leggings*1+binding_curse1+fire_protection3+mending1+unbreaking3, 9:diamond*1, 11:diamond_boots*1+protection3+unbreaking3, 17:diamond*2, 26:diamond*1"),
            ("chests/shipwreck_supply", 2, "0:poisonous_potato*2, 1:wheat*2, 2:wheat*3, 3:poisonous_potato*1, 4:paper*3, 5:coast_armor_trim_smithing_template*1, 6:poisonous_potato*1, 7:wheat*3, 8:wheat*4, 9:poisonous_potato*1, 11:coast_armor_trim_smithing_template*1, 12:potato*1, 13:paper*2, 14:poisonous_potato*1, 15:potato*1, 16:leather_leggings*1+binding_curse1, 17:paper*1, 18:leather_helmet*1+blast_protection3, 19:paper*1, 20:potato*1, 21:suspicious_stew*1, 22:paper*1, 25:bamboo*1"),
            ("chests/trial_chambers/reward", 8, "2:shield*1 d67, 6:tipped_arrow*3 poison, 14:tipped_arrow*1 poison, 15:ominous_bottle*1"),
            ("chests/bastion_treasure", 8, "0:magma_cream*2, 1:quartz*1, 2:quartz*14, 3:magma_cream*4, 5:magma_cream*1, 7:quartz*1, 8:crying_obsidian*1, 9:crying_obsidian*3, 11:magma_cream*1, 14:diamond_helmet*1, 15:diamond_spear*1+smite3 d125, 18:diamond_leggings*1, 20:magma_cream*3, 22:magma_cream*1, 23:quartz*3, 24:netherite_upgrade_smithing_template*1, 25:magma_cream*1"),
            ("chests/abandoned_camp_secret_chest", 123456789012345, "7:iron_leggings*1, 9:iron_ingot*1, 10:gold_ingot*1, 11:iron_ingot*1, 13:potion*1 swiftness, 15:potion*1 swiftness, 16:iron_ingot*1, 17:gold_ingot*1, 18:copper_ingot*1, 20:copper_ingot*1, 23:map*1"),
            ("entities/witch", 2, "12:redstone*1, 15:redstone*1, 21:redstone*2, 22:sugar*1, 25:sugar*1"),
        ] {
            let ctx = Ctx { random: Rand::seeded(seed), ..Default::default() };
            let mut slots = vec![ItemStack::EMPTY; 27];
            fill(&mut slots, roll(table, &ctx), &ctx);
            let mut have = Vec::new();
            for (i, s) in slots.iter().enumerate().filter(|(_, s)| !s.is_empty()) {
                let mut one = format!("{i}:{}*{}", name(s), s.count);
                let mut ench: Vec<String> = ["enchantments", "stored_enchantments"].iter().flat_map(|c| enchant::read(s, c)).map(|(e, l)| format!("+{}{l}", enchant::all()[e as usize].key)).collect();
                ench.sort();
                one += &ench.concat();
                if s.damage() > 0 {
                    one += &format!(" d{}", s.damage());
                }
                if let Some(Tag::Compound(p)) = s.component("potion_contents") {
                    one += &format!(" {}", strip(p.str("potion").unwrap()));
                }
                have.push(one);
            }
            assert_eq!(have.join(", "), want, "{table} {seed}");
        }
    }

    #[test]
    fn chest_loot_functions() {
        let ctx = Ctx::default();
        let roll_many = |table: &str, n: usize| -> Vec<ItemStack> { (0..n).flat_map(|_| roll(table, &ctx)).collect() };
        // enchant_randomly: mineshaft books come out as enchanted books with one stored
        // enchantment from #on_random_loot.
        let mine = roll_many("chests/abandoned_mineshaft", 300);
        let books: Vec<_> = mine.iter().filter(|s| name(s) == "enchanted_book").collect();
        assert!(!books.is_empty() && !mine.iter().any(|s| name(s) == "book"));
        let random_loot = enchant::tag("on_random_loot");
        for b in &books {
            let e = enchant::read(b, "stored_enchantments");
            assert_eq!(e.len(), 1, "{e:?}");
            assert!(random_loot.contains(&e[0].0) && e[0].1 >= 1 && e[0].1 <= enchant::all()[e[0].0 as usize].max_level as i32);
        }
        // enchant_with_levels (30-50 levels): ancient city gear is enchanted, at least once.
        let city = roll_many("chests/ancient_city", 200);
        let legs: Vec<_> = city.iter().filter(|s| name(s) == "diamond_leggings").collect();
        assert!(!legs.is_empty() && legs.iter().all(|s| !enchant::read(s, "enchantments").is_empty()));
        // set_instrument: outpost goat horns name a regular instrument.
        let outpost = roll_many("chests/pillager_outpost", 400);
        let horns: Vec<_> = outpost.iter().filter(|s| name(s) == "goat_horn").collect();
        assert!(!horns.is_empty());
        let regular = registry_set("instrument", "#minecraft:regular_goat_horns");
        assert_eq!(regular.len(), 4);
        for h in &horns {
            let i = h.component("instrument").and_then(Tag::as_str).unwrap_or("minecraft:ponder_goat_horn");
            assert!(regular.iter().any(|r| i == format!("minecraft:{r}")), "{i}");
        }
        // Explorer maps need structures: with none to find, `filtered` drops the map (vanilla).
        let wreck = roll_many("chests/shipwreck_map", 50);
        assert!(!wreck.is_empty() && wreck.iter().all(|s| name(s) != "buried_treasure_map"));
        // set_potion, set_ominous_bottle_amplifier, set_stew_effect, set_name, furnace_smelt.
        let mut potion = tool("potion");
        modify("set_potion", &serde_json::json!({"id": "minecraft:healing"}), &ctx, &mut potion);
        assert!(matches!(potion.component("potion_contents"), Some(Tag::Compound(c)) if c.str("potion") == Some("minecraft:healing")));
        let mut bottle = tool("ominous_bottle");
        modify("set_ominous_bottle_amplifier", &serde_json::json!({"amplifier": 9}), &ctx, &mut bottle);
        assert_eq!(bottle.component("ominous_bottle_amplifier").and_then(Tag::as_i64), Some(4));
        let mut stew = tool("suspicious_stew");
        modify("set_stew_effect", &serde_json::json!({"effects": [{"type": "minecraft:night_vision", "duration": 7}]}), &ctx, &mut stew);
        let Some(Tag::List(_, l)) = stew.component("suspicious_stew_effects") else { panic!("no stew effects") };
        assert_eq!(l[0].as_compound().and_then(|c| c.int("duration")), Some(140));
        let mut map = tool("map");
        modify("set_name", &serde_json::json!({"name": {"translate": "filled_map.monument"}, "target": "item_name"}), &ctx, &mut map);
        assert!(matches!(map.component("item_name"), Some(Tag::Compound(_))));
        let mut beef = ItemStack::new(items::item_id("beef").unwrap(), 3);
        modify("furnace_smelt", &serde_json::json!({}), &ctx, &mut beef);
        assert_eq!((name(&beef), beef.count), ("cooked_beef", 3));
        // set_enchantments on a book makes an enchanted book.
        let mut book = tool("book");
        modify("set_enchantments", &serde_json::json!({"enchantments": {"minecraft:wind_burst": 1}}), &ctx, &mut book);
        assert_eq!(name(&book), "enchanted_book");
        assert_eq!(enchant::read(&book, "stored_enchantments"), vec![(enchant::by_key("wind_burst").unwrap().id, 1)]);
    }

    /// Nothing may become something until the last function has had its say.
    #[test]
    fn looting_adds_to_nothing() {
        let ctx = |looting| Ctx { looting, ..Default::default() };
        let drop = |item: &str, functions: Value, looting| {
            let table = serde_json::json!({"pools": [{"rolls": 1, "entries": [{"type": "item", "name": item, "functions": functions}]}]});
            roll_json(&table, &ctx(looting)).iter().map(|s| (name(s), s.count)).collect::<Vec<_>>()
        };
        let looted = |count: i32| serde_json::json!([{"function": "set_count", "count": count}, {"function": "enchanted_count_increase", "count": 1}]);
        assert_eq!(drop("bone", looted(0), 0), []);
        assert_eq!(drop("bone", looted(0), 3), [("bone", 3)]);
        assert_eq!(drop("spider_eye", looted(-1), 0), []);
        assert_eq!(drop("spider_eye", looted(-1), 3), [("spider_eye", 3)]);
        // What was not there to be cooked comes raw.
        let mut f = looted(0);
        f.as_array_mut().unwrap().insert(1, serde_json::json!({"function": "furnace_smelt"}));
        assert_eq!(drop("rabbit", f, 2), [("rabbit", 2)]);
        // More than fits one stack, and more than a byte counts.
        assert_eq!(drop("bone", serde_json::json!([{"function": "set_count", "count": 300}]), 0), [("bone", 64), ("bone", 64), ("bone", 64), ("bone", 64), ("bone", 44)]);
        assert_eq!(drop("bone", serde_json::json!([{"function": "discard"}, {"function": "set_count", "count": 3}]), 0), []);
        // Spiders: string 0 to 2, eyes in one of three kills by a player; Looting III adds 1.5
        // of each. A vanilla server gave 248 and 184 from a hundred spiders.
        let ctx = Ctx { looting: 3, killed_by_player: true, ..Default::default() };
        let n = 4000;
        let mean = |item: &str| (0..n).flat_map(|_| roll("entities/spider", &ctx)).filter(|s| name(s) == item).map(|s| s.count as f64).sum::<f64>() / n as f64;
        assert!((mean("string") - 2.5).abs() < 0.1, "{}", mean("string"));
        assert!((mean("spider_eye") - 1.833).abs() < 0.1, "{}", mean("spider_eye"));
    }
}
