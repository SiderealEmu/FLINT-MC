//! Loot tables (vanilla 26.x data-pack format): what a roll knows, the dice, the files, and what
//! a roll is asked for. The tables themselves, made ready to roll from their JSON when they are
//! first used, are in `ready`, what the item modifiers do to a stack in `modify`.

use super::enchant;
use super::enchant_fx::PerLevel;
use super::predicate::{json_tag, tag_members as registry_tag};
use super::item::ItemStack;
use super::sequences::{Sequence, Sequences};
use crate::data::packed::Held;
use crate::data::{blocks, items};
use crate::nbt::{Compound, Tag};
use parking_lot::Mutex;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

mod modify;
mod ready;
pub mod told;
pub use modify::set_horn;
pub use ready::Age;
use modify::modify;
use ready::{Cond, Float, Int, Steps, Table};

/// What a loot roll knows about its situation.
#[derive(Clone, Default)]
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
    /// Whom to ask what the roll does not know by itself. Without it conditions about the world
    /// fail, like in vanilla those about an entity that is not there.
    pub world: Option<&'a dyn World>,
    /// The files being used, from the outermost in, by where they are: one that names itself is
    /// passed over (`LootContext.pushVisitedElement`). Starts out empty.
    pub inside: RefCell<smallvec::SmallVec<[usize; 4]>>,
}

/// What a roll asks of the world it happens in, for the tables and item modifiers of data packs
/// (vanilla's own get by with what `Ctx` holds): sim/commands/lootworld.rs. An entity is named
/// by its part in the roll: "this", "attacker"...
pub trait World {
    /// A condition about more than a roll knows by itself.
    fn holds(&self, condition: &super::predicate::Cond) -> bool;
    fn int(&self, provider: &super::predicate::IntP) -> i32;
    fn float(&self, provider: &super::predicate::FloatP) -> f32;
    /// The level of an enchantment on what the attacker holds and wears.
    fn attackers_level(&self, enchantment: &str) -> i32;
    /// The items in the slots a slot source names.
    fn slots(&self, source: &Value) -> Vec<ItemStack>;
    /// The name given to an entity, or to the block (`"block_entity"`); None where there is
    /// nothing that can have one.
    fn name_of(&self, of: &str) -> Option<Option<Tag>>;
    /// The profile of a player.
    fn profile_of(&self, of: &str) -> Option<Tag>;
    /// The data of an entity, the block entity or a command storage (`NbtProvider`).
    fn data(&self, source: &Value) -> Option<Tag>;
    /// The item components an entity has values for.
    fn components(&self, of: &str) -> Option<Vec<(String, Tag)>>;
    /// A text with its selectors, scores and data filled in, as the entity sees them.
    fn fill_in(&self, text: Tag, of: &str) -> Tag;
}

/// A roll's dice: a chest's own seed (`LootTableSeed`), the world's random sequence for the
/// table, or plain chance. The first two give the same loot as vanilla for the same seed: the
/// draws are made in vanilla's order. A copy goes on with the same dice.
#[derive(Clone, Default)]
pub struct Rand {
    /// Each table rolled takes the sequence it names from here.
    world: Option<Arc<Sequences>>,
    /// None: always plain chance.
    from: Option<Rc<RefCell<Source>>>,
}

impl std::fmt::Debug for Rand {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Rand")
    }
}

#[derive(Default)]
enum Source {
    #[default]
    Chance,
    Seed(enchant::JavaRandom),
    Sequence(Sequence),
    /// The sequence of that name, once something is drawn: others have their turn with it first.
    Awaited(Box<str>),
}

impl Rand {
    /// `withOptionalRandomSeed`: 0 means no seed.
    pub fn seeded(seed: i64) -> Rand {
        Rand { world: None, from: (seed != 0).then(|| Rc::new(RefCell::new(Source::Seed(enchant::JavaRandom::new(seed))))) }
    }

    /// The world's random sequences.
    pub fn world(world: Arc<Sequences>) -> Rand {
        Rand { world: Some(world), from: Some(Rc::default()) }
    }

    /// `LootContext.Builder.create(randomSequence)`: a new roll of a table (or a trade set)
    /// draws from the sequence it names, or from plain chance if it names none.
    pub fn begin(&self, table: &Value) {
        self.begin_at(table["random_sequence"].as_str());
    }

    fn begin_at(&self, sequence: Option<&str>) {
        if let (Some(w), Some(from)) = (&self.world, &self.from) {
            *from.borrow_mut() = sequence.map_or(Source::Chance, |id| w.begin(id).map_or_else(|| Source::Awaited(id.into()), Source::Sequence));
        }
    }

    /// Draw from whatever generator there is, None for plain chance.
    fn draw<T>(&self, f: impl FnOnce(&mut dyn enchant::Draw) -> T) -> Option<T> {
        let mut from = self.from.as_ref()?.borrow_mut();
        if let (Source::Awaited(id), Some(w)) = (&*from, &self.world) {
            let s = w.get(id);
            *from = Source::Sequence(s);
        }
        match &mut *from {
            Source::Chance | Source::Awaited(_) => None,
            Source::Seed(r) => Some(f(r)),
            Source::Sequence(s) => Some(f(&mut *s.lock())),
        }
    }

    /// 0 to `bound` - 1.
    pub fn below(&self, bound: usize) -> usize {
        self.draw(|r| r.below(bound.min(i32::MAX as usize) as i32) as usize).unwrap_or_else(|| fastrand::usize(..bound.max(1)))
    }

    /// `Mth.nextInt`: both ends included.
    pub fn between(&self, lo: i32, hi: i32) -> i32 {
        if lo >= hi { lo } else { (lo as i64 + self.below((hi as i64 - lo as i64 + 1) as usize) as i64) as i32 }
    }

    pub fn f32(&self) -> f32 {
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
    /// A structure tag ("#minecraft:on_treasure_maps"), one structure or a list of them.
    pub destination: &'a Value,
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
pub const PACK_DIRS: [&str; 3] = ["loot_table", "item_modifier", "slot_source"];

/// What the enabled data packs hold in those folders (checked by the commands' pack loader,
/// which installs nothing when a file is broken). A pack's table replaces vanilla's.
fn packs() -> &'static parking_lot::RwLock<PackFiles> {
    static P: OnceLock<parking_lot::RwLock<PackFiles>> = OnceLock::new();
    P.get_or_init(Default::default)
}

/// The data packs' loot tables, item modifiers and slot sources: "loot_table/ns:name" -> JSON.
pub type PackFiles = HashMap<String, Option<Held>>;

/// Replace the data packs' loot tables and item modifiers (at startup and on `/reload`),
/// returning the ones they replace.
pub fn replace_pack_files(files: PackFiles) -> PackFiles {
    let before = std::mem::replace(&mut *packs().write(), files);
    ready::forget();
    outsiders().lock().clear();
    *changed().lock() = Some(HashMap::new());
    before
}

/// Everything is read and checked: from now on a file is asked for once, when it is first used
/// (`ready`). Of vanilla's few ever are, so those looked at are read again then.
pub fn pack_files_settled() {
    *changed().lock() = None;
    let vanillas = std::mem::take(&mut *cache().lock());
    drop(vanillas);
}

/// The tables as plugins change them (`plugin::loot`), and what they were made with, while all
/// are looked at again and again.
type Changed = HashMap<String, (Age, Arc<Value>)>;

fn changed() -> &'static Mutex<Option<Changed>> {
    static C: Mutex<Option<Changed>> = Mutex::new(None);
    &C
}

/// The tables `from_outside` has looked at, by the plugins' changes and their id.
fn outsiders() -> &'static Mutex<HashMap<(usize, String), bool>> {
    static O: OnceLock<Mutex<HashMap<(usize, String), bool>>> = OnceLock::new();
    O.get_or_init(Default::default)
}

/// Whether a table, or anything it names, is a data pack's or a plugin's. Those may ask for
/// anything there is in the world (`Ctx.world`); vanilla's get by with what else a `Ctx` holds.
pub fn from_outside(table: &str) -> bool {
    let changes = crate::plugin::loot::get();
    let id = strip(table);
    if !id.contains(':') && changes.is_empty() && packs().read().is_empty() {
        return false;
    }
    let key = (changes.as_ptr() as usize, id.to_string());
    if let Some(known) = outsiders().lock().get(&key) {
        return *known;
    }
    let outside = is_outside(id, &mut Vec::new());
    outsiders().lock().insert(key, outside);
    outside
}

fn is_outside(table: &str, seen: &mut Vec<String>) -> bool {
    let id = strip(table);
    if id.contains(':') || crate::plugin::loot::changes(id) || packs().read().contains_key(&format!("loot_table/minecraft:{id}")) {
        return true;
    }
    if seen.iter().any(|s| s == id) {
        return false;
    }
    seen.push(id.to_string());
    load_file("loot_table", id).is_some_and(|t| names_outside(&t, seen))
}

/// Whether part of one of vanilla's tables names something that a data pack replaced.
fn names_outside(v: &Value, seen: &mut Vec<String>) -> bool {
    match v {
        Value::String(s) if s.starts_with('#') => false,
        Value::String(s) => {
            let id = strip(s);
            let p = packs().read();
            ["predicate", "item_modifier", "slot_source"].iter().any(|kind| p.contains_key(&format!("{kind}/minecraft:{id}")))
        }
        Value::Array(l) => l.iter().any(|v| names_outside(v, seen)),
        Value::Object(o) => {
            let table = o.get("type").and_then(Value::as_str).is_some_and(|t| strip(t) == "loot_table");
            let named = |v: &Value, seen: &mut Vec<String>| v.as_str().is_some_and(|t| is_outside(t, seen));
            table && o.get("value").is_some_and(|v| match v {
                Value::Array(l) => l.iter().any(|v| named(v, seen)),
                v => named(v, seen),
            }) || o.values().any(|v| names_outside(v, seen))
        }
        _ => false,
    }
}

/// Every id of a kind ("loot_table", "item_modifier"): vanilla's and the data packs', sorted.
pub fn ids(kind: &str) -> Vec<String> {
    let prefix = format!("{kind}/");
    let mut out: Vec<String> = items::datapack_list(&prefix).filter_map(|p| p.strip_prefix(&prefix)).map(|n| crate::data::start_files::full(n.strip_suffix(".json").unwrap_or(n))).collect();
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
    Cond::of(c).holds(ctx)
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
    // Plugins may change any loot table (`plugin::loot`).
    if kind != "loot_table" || !crate::plugin::loot::changes(name) {
        return load_file(kind, name);
    }
    let age = Age::now();
    if let Some((_, made)) = changed().lock().as_ref().and_then(|c| c.get(name)).filter(|(of, _)| *of == age) {
        return Some(made.clone());
    }
    // (A table that does not exist stays missing: changes only change tables.)
    let made = Arc::new(crate::plugin::loot::changed(name, &*load_file(kind, name)?));
    if let Some(c) = changed().lock().as_mut() {
        c.insert(name.to_string(), (age, made.clone()));
    }
    Some(made)
}

fn load_file(kind: &str, name: &str) -> Option<Arc<Value>> {
    {
        let p = packs().read();
        if !p.is_empty() {
            if let Some(v) = p.get(&pack_key(kind, name)) {
                return v.as_ref().map(Held::get);
            }
        }
    }
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    if name.contains(':') {
        // Not vanilla's: a plugin's (the loot table of its block), which its content keeps, or a
        // file that packs bring for the start.
        if let Some(v) = crate::plugin::content::datapack_json(kind, name) {
            return Some(v);
        }
    }
    let key = format!("{kind}/{name}");
    if items::hidden(&key) {
        return None;
    }
    if kind == "villager_trade" {
        if let Some(have) = cache().lock().get(&key) {
            return have.clone();
        }
        // (What it does with its items may name other files: the cache is free meanwhile.)
        let read = items::datapack_json(&key).map(|mut v| {
            crate::plugin::loot::name_own_goods(&mut v);
            super::trade::as_read(&mut v);
            Arc::new(v)
        });
        return cache().lock().entry(key).or_insert(read).clone();
    }
    cache().lock().entry(key.clone()).or_insert_with(|| items::datapack_json(&key).map(Arc::new)).clone()
}

/// Roll a loot table ("blocks/stone", "entities/zombie"...). Unknown tables drop nothing.
pub fn roll(table: &str, ctx: &Ctx) -> Vec<ItemStack> {
    let mut out = Vec::new();
    ready::TABLES.with(table, ctx, &mut |t| out = t.roll(ctx));
    out
}

/// Roll a loot table given in its data-pack form (an inline table in a command).
pub fn roll_json(table: &Value, ctx: &Ctx) -> Vec<ItemStack> {
    Table::of(table).roll(ctx)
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
    // (What packs brought lies packed up, and need not be read for this.)
    let brought = {
        let p = packs().read();
        if p.is_empty() { None } else { p.get(&pack_key(kind, name)).map(Option::is_some) }
    };
    brought.unwrap_or_else(|| load(kind, name).is_some())
}

fn pack_key(kind: &str, name: &str) -> String {
    [kind, if name.contains(':') { "/" } else { "/minecraft:" }, name].concat()
}

/// A loot table or an item modifier written out in a command. It is made ready when it is first used, and
/// again only once the data packs were loaded anew: functions use the same one many times in every tick.
pub struct Written<T> {
    tag: Tag,
    made: parking_lot::RwLock<Option<(Age, Arc<T>)>>,
}

impl<T> Written<T> {
    pub fn new(tag: Tag) -> Arc<Written<T>> {
        Arc::new(Written { tag, made: Default::default() })
    }

    fn ready(&self, read: fn(&Value) -> T) -> Arc<T> {
        let age = Age::now();
        if let Some((of, made)) = &*self.made.read()
            && *of == age
        {
            return made.clone();
        }
        let made = Arc::new(read(&super::predicate::tag_json(&self.tag)));
        *self.made.write() = Some((age, made.clone()));
        made
    }
}

impl Written<Modifier> {
    pub fn get(&self) -> Arc<Modifier> {
        self.ready(Modifier::of)
    }
}

impl Written<Whole> {
    pub fn roll(&self, ctx: &Ctx) -> Vec<ItemStack> {
        self.ready(|v| Whole(Table::of(v))).0.roll(ctx)
    }
}

impl<T> std::fmt::Debug for Written<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        self.tag.fmt(f)
    }
}

impl<T> PartialEq for Written<T> {
    fn eq(&self, other: &Written<T>) -> bool {
        self.tag == other.tag
    }
}

/// A loot table that no file holds.
pub struct Whole(Table);

/// An item modifier: one function, a list of them, or an `item_modifier` id.
pub struct Modifier(Steps);

impl Modifier {
    pub fn of(m: &Value) -> Modifier {
        Modifier(Steps::of(m))
    }

    /// The one of a file.
    pub fn named(id: &str) -> Modifier {
        Modifier(Steps::named(id))
    }

    /// What it makes of one stack, as `/item modify` does: nothing may be left (`discard`).
    pub fn apply(&self, ctx: &Ctx, stack: ItemStack) -> ItemStack {
        self.0.run(ctx, Rolled::new(stack)).stack
    }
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

    /// After something that may have changed the stack, which held `was`.
    fn since(mut self, was: u8) -> Self {
        if self.stack.count != was {
            self.count = self.stack.count as i32;
        }
        self
    }
}

/// The items of a tag entry. 26.x names the tag under "items"
/// ("#minecraft:creeper_drop_music_discs"), which can also be an item or a list of them.
fn tag_members(e: &Value) -> Vec<u16> {
    match &e["items"] {
        Value::Array(l) => return l.iter().filter_map(|i| items::item_id(i.as_str()?)).collect(),
        Value::String(i) if !i.starts_with('#') => return items::item_id(i).into_iter().collect(),
        _ => {}
    }
    let tag = e["name"].as_str().or_else(|| e["items"].as_str()).unwrap_or("");
    let tag = tag.strip_prefix('#').unwrap_or(tag);
    // (In the order the tag lists them: a table that takes one of them, or all, goes by it.)
    let named = if tag.contains(':') { tag.to_string() } else { format!("minecraft:{tag}") };
    registry_tag("item", &named).unwrap_or_default().iter().filter_map(|i| items::item_id(i)).collect()
}

fn level_on(s: Option<&ItemStack>, enchantment: &str) -> i32 {
    s.map_or(0, |s| enchant::level(s, enchantment))
}

/// The enchantment of the attacker a condition or a function asks for.
fn of_attacker(enchantment: &Value) -> Box<str> {
    enchantment.as_str().unwrap_or("looting").into()
}

/// `EnchantmentHelper.getEnchantmentLevel` of who killed or attacked.
fn attackers_level(enchantment: &str, ctx: &Ctx) -> i32 {
    match ctx.world {
        Some(w) => w.attackers_level(enchantment),
        None if strip(enchantment) == "looting" => ctx.looting as i32,
        None => 0,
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

fn state_matches(state: u16, props: &Value) -> bool {
    let Value::Object(m) = props else { return true };
    let reg = blocks::registry();
    m.iter().all(|(k, want)| {
        let Some(have) = reg.prop(state, k) else { return false };
        match want {
            Value::String(s) => have == s || blocks::value_is(reg.values(state, k), have, s),
            Value::Object(_) => blocks::value_between(reg.values(state, k), have, want["min"].as_str(), want["max"].as_str()),
            _ => false,
        }
    })
}

fn range_ok(v: f64, r: &Value) -> bool {
    match r {
        Value::Null => true,
        Value::Number(n) => n.as_f64() == Some(v),
        Value::Object(m) => m.get("min").and_then(|x| x.as_f64()).is_none_or(|mn| v >= mn) && m.get("max").and_then(|x| x.as_f64()).is_none_or(|mx| v <= mx),
        _ => true,
    }
}

/// A float provider (`ContextFloatProvider.getFloat`).
fn number(v: &Value, ctx: &Ctx) -> f32 {
    Float::of(v).get(ctx)
}

/// An int provider (`ContextIntProvider.getInt`).
fn int_range(v: &Value, ctx: &Ctx) -> i32 {
    Int::of(v).get(ctx)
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

/// Whether an item passes an item predicate (vanilla `ItemPredicate`).
pub(crate) fn item_matches(s: &ItemStack, p: &Value) -> bool {
    p.is_null() || super::predicate::item_pred(&super::predicate::json_tag(p)).is_ok_and(|p| super::component_tests::item(&p, s))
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
