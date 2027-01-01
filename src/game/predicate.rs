//! Loot predicates and number providers in their 26.x form (vanilla `LootItemCondition`,
//! `ContextFloatProvider`, `ContextIntProvider`, `EntityPredicate`, `LocationPredicate`,
//! `ItemPredicate`...), decoded from NBT (inline in commands) or JSON (data packs) into a
//! tree that the simulation evaluates (sim/commands/predicate.rs).
//!
//! Decoding follows vanilla's codecs closely enough to give the same error messages for
//! the usual mistakes ("No key type in MapLike[{}]", unknown types and registry elements).

use super::{component_format, predicate_format};
use super::enchant_fx::PerLevel;
use super::envattr::{Attr, Kind, Val};
use crate::command::snbt;
use crate::nbt::{Compound, Tag};
use parking_lot::RwLock;
use std::collections::{BTreeMap, HashMap};
use rustc_hash::FxHashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

pub type DR<T> = Result<T, String>;

// ---------------------------------------------------------------------------------------
// Data-pack entries (predicates and number providers from the enabled packs).

fn packs() -> &'static RwLock<BTreeMap<String, Tag>> {
    static P: OnceLock<RwLock<BTreeMap<String, Tag>>> = OnceLock::new();
    P.get_or_init(|| RwLock::new(BTreeMap::new()))
}

/// Counts the changes of `packs`.
static PACKS_LOAD: AtomicU64 = AtomicU64::new(0);

/// What the entries of one registry say, each read when it is first asked for: data packs test
/// their conditions many times a tick.
pub struct Entries<T> {
    dir: &'static str,
    read: fn(&Tag) -> DR<T>,
    known: RwLock<Option<Known<T>>>,
}

/// What was read from one load of the data packs and their tags. (None: there is no such entry, or
/// it makes no sense.)
struct Known<T> {
    load: (u64, u64),
    entries: FxHashMap<String, Option<Arc<T>>>,
}

pub static CONDITIONS: Entries<Cond> = Entries { dir: "predicate", read: condition, known: RwLock::new(None) };
pub static FLOATS: Entries<FloatP> = Entries { dir: "context_float_provider", read: float_provider, known: RwLock::new(None) };
pub static INTS: Entries<IntP> = Entries { dir: "context_int_provider", read: int_provider, known: RwLock::new(None) };

impl<T> Entries<T> {
    pub fn get(&self, id: &str) -> Option<Arc<T>> {
        // (These come first: what changes while an entry is read makes it an old one.)
        let load = (PACKS_LOAD.load(Relaxed), crate::data::items::overlay_load());
        if let Some(k) = &*self.known.read()
            && k.load == load
            && let Some(e) = k.entries.get(id)
        {
            return e.clone();
        }
        let e = registry_entry(self.dir, id).and_then(|t| (self.read)(&t).ok()).map(Arc::new);
        let mut known = self.known.write();
        let k = known.get_or_insert_with(|| Known { load, entries: Default::default() });
        if k.load != load {
            *k = Known { load, entries: Default::default() };
        }
        k.entries.insert(id.to_string(), e.clone());
        e
    }
}

/// The registries whose data-pack entries are kept here.
pub const PACK_DIRS: [&str; 5] = ["predicate", "context_float_provider", "context_int_provider", "test_instance", "test_environment"];

/// Registries vanilla loads with the world (`RegistryDataLoader`): `/reload` keeps the
/// entries the server started with.
fn world_registry(key: &str) -> bool {
    key.starts_with("test_instance/") || key.starts_with("test_environment/")
}

/// Replace the data-pack entries (on `/reload` and at startup): "predicate/ns:name" -> JSON.
pub fn set_pack_entries(files: impl Iterator<Item = (String, Tag)>) {
    static LOADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let first = !LOADED.swap(true, std::sync::atomic::Ordering::Relaxed);
    let mut p = packs().write();
    PACKS_LOAD.fetch_add(1, Relaxed);
    p.retain(|k, _| !first && world_registry(k));
    for (k, v) in files {
        if first || !world_registry(&k) {
            p.insert(k, v);
        }
    }
}

/// The data-pack entries as they are, for `restore_pack_entries` when a reload fails.
pub fn pack_entries() -> BTreeMap<String, Tag> {
    packs().read().clone()
}

/// Put back what `pack_entries` returned.
pub fn restore_pack_entries(saved: BTreeMap<String, Tag>) {
    let mut p = packs().write();
    PACKS_LOAD.fetch_add(1, Relaxed);
    *p = saved;
}

/// A registry entry from the data packs or the vanilla data, as NBT.
pub fn registry_entry(dir: &str, id: &str) -> Option<Tag> {
    let full = full(id);
    if let Some(t) = packs().read().get(&format!("{dir}/{full}")) {
        return Some(t.clone());
    }
    let short = full.strip_prefix("minecraft:").unwrap_or(&full);
    crate::data::items::datapack_json(&format!("{dir}/{short}")).map(|v| json_tag(&v))
}

/// The ids the data packs add to a registry, sorted.
pub fn pack_ids(dir: &str) -> Vec<String> {
    let prefix = format!("{dir}/");
    packs().read().keys().filter_map(|k| k.strip_prefix(&prefix).map(str::to_string)).collect()
}

pub fn registry_has(dir: &str, id: &str) -> bool {
    let full = full(id);
    if packs().read().contains_key(&format!("{dir}/{full}")) {
        return true;
    }
    let path = format!("{dir}/{}", full.strip_prefix("minecraft:").unwrap_or(&full));
    crate::data::start_files::has(&path) || crate::vanilla::datapack().contains(&path) && !crate::data::items::hidden(&path)
}

fn full(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

/// What an NBT value is in JSON, where there is only one kind of number and no other lists.
pub fn tag_json(t: &Tag) -> serde_json::Value {
    to_json(t, false)
}

/// `nulls`: the tag comes from JSON, with [`codec::NULL`](super::codec::NULL) in it.
fn to_json(t: &Tag, nulls: bool) -> serde_json::Value {
    use serde_json::Value;
    match t {
        t if nulls && super::codec::is_null(t) => Value::Null,
        Tag::Byte(b @ (0 | 1)) => Value::Bool(*b == 1),
        Tag::Byte(v) => Value::from(*v),
        Tag::Short(v) => Value::from(*v),
        Tag::Int(v) => Value::from(*v),
        Tag::Long(v) => Value::from(*v),
        Tag::Float(v) => Value::from(*v),
        Tag::Double(v) => Value::from(*v),
        Tag::String(s) => Value::String(s.clone()),
        Tag::List(_, l) => Value::Array(l.iter().map(|t| to_json(t, nulls)).collect()),
        Tag::ByteArray(l) => l.iter().map(|v| *v as i8).collect(),
        Tag::IntArray(l) => l.iter().copied().collect(),
        Tag::LongArray(l) => l.iter().copied().collect(),
        Tag::Compound(c) => Value::Object(c.0.iter().map(|(k, v)| (k.to_string(), to_json(v, nulls))).collect()),
    }
}

/// Stands before a value that JSON cannot hold as it is.
const TYPED: &str = "\u{f8ff}nbt:";

/// A value that is the same again after `tag_json` and `json_tag`: itself, or if JSON would
/// lose the kinds of its numbers, written in a string.
pub fn typed(t: &Tag) -> Tag {
    if json_tag(&tag_json(t)) == *t { t.clone() } else { Tag::String(format!("{TYPED}{}", snbt::to_snbt(t))) }
}

/// The same value with nothing written in a string by [`typed`].
pub fn plain(t: &Tag) -> Tag {
    match t {
        Tag::String(s) => s.strip_prefix(TYPED).and_then(|s| snbt::parse_str(s).ok()).unwrap_or_else(|| t.clone()),
        Tag::Compound(c) => Tag::Compound(Compound::of(c.0.iter().map(|(k, v)| (k.clone(), plain(v))).collect())),
        Tag::List(_, l) => super::codec::list_of(l.iter().map(plain).collect()),
        t => t.clone(),
    }
}

/// A data-pack JSON value as NBT, the way vanilla's JsonOps-to-NbtOps conversion does it.
pub fn json_tag(v: &serde_json::Value) -> Tag {
    use serde_json::Value;
    match v {
        Value::Null => super::codec::NULL,
        Value::Bool(b) => Tag::Byte(*b as i8),
        Value::Number(n) => match n.as_i64() {
            Some(i) if i32::try_from(i).is_ok() => Tag::Int(i as i32),
            Some(i) => Tag::Long(i),
            None => Tag::Double(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(x) => match x.strip_prefix(TYPED).map(snbt::parse_str) {
            Some(Ok(t)) => t,
            _ => Tag::String(x.clone()),
        },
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

// ---------------------------------------------------------------------------------------
// The tree.

/// A loot condition.
#[derive(Clone, Debug)]
pub enum Cond {
    AllOf(Vec<Cond>),
    AnyOf(Vec<Cond>),
    Inverted(Box<Cond>),
    /// A predicate from the registry, looked up when tested.
    Ref(String),
    RandomChance(Box<FloatP>),
    /// `random_chance_with_enchanted_bonus`: the unenchanted chance (commands have no
    /// attacker, so the enchanted chance never applies).
    /// `random_chance_with_enchanted_bonus`: by the level of the enchantment the attacker has.
    RandomChanceEnchanted { enchantment: String, without: f32, with: PerLevel },
    Entity { target: Target, pred: Option<EntityPred> },
    Scores { target: Target, scores: Vec<(String, IntRange)> },
    FloatCheck(Box<FloatP>, FloatRange),
    IntCheck(Box<IntP>, IntRange),
    KilledByPlayer,
    SurvivesExplosion,
    Location { pred: Option<Box<LocPred>>, offset: [i32; 3] },
    MatchBlock(BlockPred),
    MatchTool(Option<ItemPred>),
    /// `table_bonus`: the chance for each level of an enchantment on the tool.
    TableBonus(String, Vec<f32>),
    Time { clock: String, period: Option<i64>, value: IntRange },
    Weather { raining: Option<bool>, thundering: Option<bool> },
    /// `damage_source_properties` (None: any damage source).
    DamageSource(Option<Box<DmgSrcPred>>),
    EnchantmentActive(bool),
    /// An environment attribute is this right now.
    EnvAttribute(Attr, Val),
}

/// Which entity of the loot context a condition looks at (vanilla `LootContext.EntityTarget`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    This,
    Attacker,
    DirectAttacker,
    AttackingPlayer,
    TargetEntity,
    InteractingEntity,
}

#[derive(Clone, Copy, Debug)]
pub enum Unary {
    Abs,
    Ceil,
    Floor,
    Round,
    Trunc,
    Negate,
    Sqrt,
    Sin,
    Cos,
}

#[derive(Clone, Copy, Debug)]
pub enum Binary {
    Sub,
    Div,
    Mod,
    FloorDiv,
    FloorMod,
}

#[derive(Clone, Copy, Debug)]
pub enum Aggregate {
    Sum,
    Product,
    Min,
    Max,
    Avg,
    Length,
}

/// Where a `storage` number provider reads.
#[derive(Clone, Debug)]
pub struct Stored {
    pub storage: String,
    pub path: crate::command::args::NbtPath,
}

#[derive(Clone, Debug)]
pub enum FloatP {
    Const(f32),
    Ref(String),
    Uniform(Box<FloatP>, Box<FloatP>),
    Unary(Unary, Box<FloatP>),
    Binary(Binary, Box<FloatP>, Box<FloatP>),
    Aggregate(Aggregate, Vec<FloatP>),
    Pow(Box<FloatP>, Box<FloatP>),
    Conditional(Box<Cond>, Box<FloatP>, Box<FloatP>),
    Dispatch(Vec<(Cond, FloatP)>, Box<FloatP>),
    Weighted(Vec<(FloatP, i32)>),
    Storage(Stored, Box<FloatP>),
    FromInt(Box<IntP>),
    EnchantmentLevel(Box<super::enchant_fx::PerLevel>),
    EnvAttribute(Attr),
}

#[derive(Clone, Debug)]
pub enum ScoreHolder {
    Context(Target),
    Fixed(std::sync::Arc<str>),
}

#[derive(Clone, Debug)]
pub enum IntP {
    Const(i32),
    Ref(String),
    Uniform(Box<IntP>, Box<IntP>),
    Binomial(Box<IntP>, Box<FloatP>),
    Unary(Unary, Box<IntP>),
    Binary(Binary, Box<IntP>, Box<IntP>),
    Aggregate(Aggregate, Vec<IntP>),
    Pow(Box<IntP>, Box<IntP>),
    Conditional(Box<Cond>, Box<IntP>, Box<IntP>),
    Dispatch(Vec<(Cond, IntP)>, Box<IntP>),
    Weighted(Vec<(IntP, i32)>),
    Storage(Stored, Box<IntP>),
    Score(ScoreHolder, String, Box<IntP>),
    FromFloat(Box<FloatP>),
}

/// `IntRangePredicate`: one value or optional bounds, each a number provider.
#[derive(Clone, Debug)]
pub enum IntRange {
    Point(Box<IntP>),
    Line(Option<Box<IntP>>, Option<Box<IntP>>),
}

#[derive(Clone, Debug)]
pub enum FloatRange {
    Point(Box<FloatP>),
    Line(Option<Box<FloatP>>, Option<Box<FloatP>>),
}

/// `MinMaxBounds`: fixed bounds.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bounds {
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Bounds {
    pub fn any(&self) -> bool {
        self.min.is_none() && self.max.is_none()
    }
    pub fn matches(&self, v: f64) -> bool {
        self.min.is_none_or(|m| m <= v) && self.max.is_none_or(|m| v <= m)
    }
    /// Compare a squared value (distances) with the squares of the bounds, negative ones too.
    pub fn matches_sqr(&self, v: f64) -> bool {
        self.min.is_none_or(|m| v >= m * m) && self.max.is_none_or(|m| v <= m * m)
    }
}

/// A set of registry elements (`"id"`, `"#tag"` or a list of ids), held as full ids.
#[derive(Clone, Debug, Default)]
pub struct Holders(pub Vec<String>);

impl Holders {
    pub fn has(&self, id: &str) -> bool {
        if id.contains(':') { self.0.iter().any(|x| x == id) } else { self.0.iter().any(|x| x.strip_prefix("minecraft:") == Some(id)) }
    }
}

#[derive(Clone, Debug, Default)]
pub struct EntityPred {
    pub parts: Vec<EPart>,
}

#[derive(Clone, Debug)]
pub enum EPart {
    Type(Holders),
    // Boxed: a list of parts takes the size of the largest kind for each.
    Location(Box<LocPred>),
    SteppingOn(Box<LocPred>),
    MovementAffectedBy(Box<LocPred>),
    Distance(Distance),
    Movement(Box<[Bounds; 7]>),
    Effects(Vec<(String, EffectPred)>),
    Nbt(Compound),
    Flags(Vec<(Flag, bool)>),
    Equipment(Vec<(i32, ItemPred)>),
    Periodic(i32),
    Vehicle(Box<EntityPred>),
    Passenger(Box<EntityPred>),
    Targeted(Box<EntityPred>),
    Team(String),
    Slots(Vec<(Vec<i32>, ItemPred)>),
    Components(Compound),
    PartialComponents(Vec<CompPred>),
    Tags { any: Option<Vec<Arc<str>>>, all: Option<Vec<Arc<str>>>, none: Option<Vec<Arc<str>>> },
    Player(Box<PlayerPred>),
    Sheep(Option<bool>),
    CubeMob(Bounds),
    Raider { has_raid: bool, captain: bool },
    /// `LightningBoltPredicate`: blocks the bolt set on fire, an entity it struck.
    Lightning { fire: Bounds, struck: Option<Box<EntityPred>> },
    FishingHook(Option<bool>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Flag {
    OnGround,
    OnFire,
    Sneaking,
    Sprinting,
    Swimming,
    Flying,
    Baby,
    InWater,
    FallFlying,
}

#[derive(Clone, Debug, Default)]
pub struct Distance {
    pub x: Bounds,
    pub y: Bounds,
    pub z: Bounds,
    pub horizontal: Bounds,
    pub absolute: Bounds,
}

#[derive(Clone, Debug, Default)]
pub struct EffectPred {
    pub amplifier: Bounds,
    pub duration: Bounds,
    pub ambient: Option<bool>,
    pub visible: Option<bool>,
}

#[derive(Clone, Debug, Default)]
pub struct PlayerPred {
    pub level: Bounds,
    pub food: Bounds,
    pub saturation: Bounds,
    pub gamemodes: Option<Vec<u8>>,
    pub stats: Vec<(crate::game::stats::Stat, Bounds)>,
    pub recipes: Vec<(String, bool)>,
    pub advancements: Vec<(String, AdvCheck)>,
    pub looking_at: Option<EntityPred>,
    pub input: Vec<(usize, bool)>,
}

impl PlayerPred {
    /// Asks for nothing but the player's advancements.
    fn only_advancements(&self) -> bool {
        let PlayerPred { level, food, saturation, gamemodes, stats, recipes, advancements: _, looking_at, input } = self;
        let any = [level, food, saturation].iter().all(|b| b.any());
        any && gamemodes.is_none() && stats.is_empty() && recipes.is_empty() && looking_at.is_none() && input.is_empty()
    }
}

impl Cond {
    /// Whether what it comes to for a player (`this`) hangs on nothing but the player's own
    /// advancements.
    pub fn only_advancements(&self) -> bool {
        match self {
            Cond::AllOf(l) | Cond::AnyOf(l) => l.iter().all(Cond::only_advancements),
            Cond::Inverted(c) => c.only_advancements(),
            Cond::Entity { target: Target::This, pred: Some(p) } => p.parts.iter().all(|p| matches!(p, EPart::Player(p) if p.only_advancements())),
            _ => false,
        }
    }

    /// Whether it hangs on nothing but the biome and the dimension a player (`this`) is in.
    pub fn only_biomes(&self) -> bool {
        match self {
            Cond::AllOf(l) | Cond::AnyOf(l) => l.iter().all(Cond::only_biomes),
            Cond::Inverted(c) => c.only_biomes(),
            Cond::Entity { target: Target::This, pred: Some(p) } => p.parts.iter().all(|p| matches!(p, EPart::Location(l) if l.only_biomes())),
            _ => false,
        }
    }
}

impl LocPred {
    fn only_biomes(&self) -> bool {
        let LocPred { x, y, z, biomes: _, dimension: _, structures, smokey, light, block, fluid, can_see_sky } = self;
        let anywhere = [x, y, z].iter().all(|b| b.any());
        anywhere && structures.is_none() && smokey.is_none() && light.is_none() && block.is_none() && fluid.is_none() && can_see_sky.is_none()
    }
}

#[derive(Clone, Debug)]
pub enum AdvCheck {
    Done(bool),
    Criteria(Vec<(String, bool)>),
}

#[derive(Clone, Debug, Default)]
pub struct LocPred {
    pub x: Bounds,
    pub y: Bounds,
    pub z: Bounds,
    pub biomes: Option<Holders>,
    pub structures: Option<Holders>,
    pub dimension: Option<String>,
    pub smokey: Option<bool>,
    pub light: Option<Bounds>,
    pub block: Option<BlockPred>,
    pub fluid: Option<FluidPred>,
    pub can_see_sky: Option<bool>,
}

#[derive(Clone, Debug, Default)]
pub struct BlockPred {
    pub blocks: Option<Holders>,
    pub state: Vec<(String, StateMatch)>,
    pub nbt: Option<Compound>,
    pub components: Option<Compound>,
    pub partial: Vec<CompPred>,
}

#[derive(Clone, Debug)]
pub enum StateMatch {
    Exact(String),
    Range(Option<String>, Option<String>),
}

impl StateMatch {
    /// Whether a property with these `values` that is `have` right now passes.
    pub fn passes(&self, values: &[&str], have: &str) -> bool {
        match self {
            StateMatch::Exact(v) => crate::data::blocks::value_is(values, have, v),
            StateMatch::Range(low, high) => crate::data::blocks::value_between(values, have, low.as_deref(), high.as_deref()),
        }
    }

    /// Whether a block state passes all of these.
    pub fn all(tests: &[(String, StateMatch)], state: u16) -> bool {
        let r = crate::data::blocks::registry();
        tests.iter().all(|(k, m)| r.prop(state, k).is_some_and(|have| m.passes(r.values(state, k), have)))
    }
}

#[derive(Clone, Debug, Default)]
pub struct FluidPred {
    pub fluids: Option<Holders>,
    pub state: Vec<(String, StateMatch)>,
}

#[derive(Clone, Debug, Default)]
pub struct ItemPred {
    pub items: Option<Holders>,
    pub count: Bounds,
    /// Exact component values (`components`).
    pub components: Option<Compound>,
    /// Data component predicates (`predicates`).
    pub partial: Vec<CompPred>,
}

/// A data component predicate (`predicates` of an item predicate): the component it
/// reads and the vanilla test, kept as NBT and run by the simulation.
#[derive(Clone, Debug)]
pub struct CompPred {
    pub ty: String,
    pub value: Tag,
}

// ---------------------------------------------------------------------------------------
// Decoding helpers with vanilla's DataFixerUpper messages.

/// SNBT as vanilla prints a tag in codec errors (`StringTagVisitor`: keys in alphabetical
/// order).
pub fn show(t: &Tag) -> String {
    if super::codec::is_quiet() {
        return String::new();
    }
    if super::codec::is_json() { to_json(t, true).to_string() } else { snbt::to_snbt(t) }
}

fn map(t: &Tag) -> DR<&Compound> {
    t.as_compound().ok_or_else(|| format!("Not a map: {}", show(t)))
}

fn req<'a>(c: &'a Compound, k: &str) -> DR<&'a Tag> {
    c.get(k).ok_or_else(|| format!("No key {k} in MapLike[{}]", show(&Tag::Compound(c.clone()))))
}

fn num(t: &Tag) -> DR<f64> {
    t.as_f64().ok_or_else(|| "Not a number".to_string())
}

fn float(t: &Tag) -> DR<f32> {
    Ok(num(t)? as f32)
}

/// `Codec.INT`: `Number.intValue()` of any numeric tag.
fn int(t: &Tag) -> DR<i32> {
    match t {
        Tag::Float(f) => Ok(*f as i32),
        Tag::Double(f) => Ok(*f as i32),
        _ => t.as_i64().map(|v| v as i32).ok_or_else(|| "Not a number".to_string()),
    }
}

fn boolean(t: &Tag) -> DR<bool> {
    match t {
        Tag::Byte(b) => Ok(*b != 0),
        _ => num(t).map(|v| v != 0.0),
    }
}

fn string(t: &Tag) -> DR<&str> {
    t.as_str().ok_or_else(|| "Not a string".to_string())
}

fn ident(t: &Tag) -> DR<String> {
    super::codec::id(t).result()
}

fn opt<'a>(c: &'a Compound, k: &str) -> Option<&'a Tag> {
    c.get(k)
}

fn opt_bool(c: &Compound, k: &str) -> DR<Option<bool>> {
    opt(c, k).map(boolean).transpose()
}

fn list(t: &Tag) -> DR<&[Tag]> {
    match t {
        Tag::List(_, l) => Ok(l.as_slice()),
        _ => Err(format!("Not a list: {}", show(t))),
    }
}

fn either<T>(first: DR<T>, second: impl FnOnce() -> DR<T>) -> DR<T> {
    match first {
        Ok(v) => Ok(v),
        Err(a) => match second() {
            Ok(v) => Ok(v),
            Err(b) => Err(format!("Failed to parse either. First: {a}; Second: {b}")),
        },
    }
}

/// `MinMaxBounds`: a number or `{min, max}`.
pub fn bounds(t: &Tag) -> DR<Bounds> {
    either(
        map(t).and_then(|c| Ok(Bounds { min: opt(c, "min").map(num).transpose()?, max: opt(c, "max").map(num).transpose()? })),
        || num(t).map(|v| Bounds { min: Some(v), max: Some(v) }),
    )
}

fn opt_bounds(c: &Compound, k: &str) -> DR<Bounds> {
    Ok(opt(c, k).map(bounds).transpose()?.unwrap_or_default())
}

/// The members of the tags that were asked for since a load of the data packs' tags.
type TagsRead = (u64, HashMap<String, Option<Vec<String>>>);
static TAGS_READ: std::sync::LazyLock<RwLock<TagsRead>> = std::sync::LazyLock::new(Default::default);

/// Members of a vanilla tag (`tags/<dir>/<name>.json`, nested tags resolved).
pub fn tag_members(dir: &str, id: &str) -> Option<Vec<String>> {
    let (key, load) = (format!("{dir}#{id}"), crate::data::items::overlay_load());
    {
        let known = TAGS_READ.read();
        if known.0 == load
            && let Some(v) = known.1.get(&key)
        {
            return v.clone();
        }
    }
    let r = read_tag(dir, id);
    let mut known = TAGS_READ.write();
    if known.0 != load {
        *known = (load, HashMap::new());
    }
    known.1.insert(key, r.clone());
    r
}

/// The same, for who asks once: it is not kept.
pub fn read_tag(dir: &str, id: &str) -> Option<Vec<String>> {
    fn walk(dir: &str, id: &str, depth: u8, out: &mut Vec<String>) -> bool {
        // Tags of other namespaces come from data packs, under "tags/<dir>/<ns>:<path>".
        let short = id.strip_prefix("minecraft:").unwrap_or(id);
        let Some(j) = crate::data::items::datapack_json(&format!("tags/{dir}/{short}")) else { return false };
        for v in j.get("values").and_then(|v| v.as_array()).into_iter().flatten() {
            let (s, required) = match v {
                serde_json::Value::String(s) => (s.as_str(), true),
                serde_json::Value::Object(o) => (o.get("id").and_then(|x| x.as_str()).unwrap_or(""), o.get("required").and_then(|x| x.as_bool()).unwrap_or(true)),
                _ => continue,
            };
            match s.strip_prefix('#') {
                Some(t) if depth < 16 => {
                    if !walk(dir, &full(t), depth + 1, out) && required {
                        return false;
                    }
                }
                Some(_) => {}
                None => {
                    let id = full(s);
                    if !out.contains(&id) {
                        out.push(id);
                    }
                }
            }
        }
        true
    }
    let mut out = Vec::new();
    walk(dir, &full(id), 0, &mut out).then_some(out)
}

/// Whether a tag of a registry lists an id.
pub fn in_tag(dir: &str, tag: &str, id: &str) -> bool {
    {
        let known = TAGS_READ.read();
        if known.0 == crate::data::items::overlay_load()
            && let Some(members) = known.1.get(&format!("{dir}#{tag}"))
        {
            return members.as_ref().is_some_and(|m| m.iter().any(|e| e == id));
        }
    }
    tag_members(dir, tag).is_some_and(|m| m.iter().any(|e| e == id))
}

#[test]
fn tags_list_ids() {
    // Twice: the first lookup reads the tag, the next finds it read.
    for _ in 0..2 {
        assert!(in_tag("block", "minecraft:logs", "minecraft:oak_log") && !in_tag("block", "minecraft:logs", "minecraft:stone"));
        assert!(in_tag("entity_type", "minecraft:skeletons", "minecraft:stray") && !in_tag("item", "minecraft:no_such_tag", "minecraft:stick"));
    }
    assert!(tag_members("worldgen/biome", "minecraft:is_forest").is_some_and(|m| m.contains(&"minecraft:birch_forest".to_string())));
}

/// Whether a registry has an element (the registries predicates name).
pub fn element_exists(reg: &str, id: &str) -> bool {
    let Some(short) = id.strip_prefix("minecraft:") else {
        // Other namespaces only come from data packs, and blocks and items from plugins.
        return match reg {
            "block" => crate::data::blocks::registry().block(id).is_some(),
            "item" => crate::plugin::content::get().is_some_and(|c| c.item(id).is_some()),
            _ => (PACK_DIRS.contains(&reg) || crate::data::start_files::REGISTRIES.contains(&reg)) && registry_has(reg, id),
        };
    };
    match reg {
        "item" => crate::data::items::item_id(short).is_some(),
        "block" => crate::data::blocks::registry().block(short).is_some(),
        "entity_type" => crate::game::mob::types::by_name(short).is_some() || NON_MOB_ENTITIES.contains(&short),
        "fluid" => matches!(short, "empty" | "water" | "lava"),
        "game_event" => crate::game::gameevent::GameEvent::by_name(short).is_some(),
        "potion" => crate::game::effect::is_potion(short),
        "point_of_interest_type" => crate::game::mob::poi::Kind::from_name(short).is_some(),
        "mob_effect" => crate::game::effect::by_name(short).is_some(),
        "worldgen/biome" => crate::data::blocks::registry().biome(short).is_some(),
        "dimension" => true,
        _ => registry_has(reg, id),
    }
}

/// Entity types the mob registry does not list.
const NON_MOB_ENTITIES: [&str; 6] = ["player", "item", "experience_orb", "falling_block", "tnt", "lightning_bolt"];

/// `RegistryCodecs.holderSet`: `"#tag"`, a list of ids, or one id.
fn holders(t: &Tag, reg: &'static str) -> DR<Holders> {
    Ok(Holders(match super::codec::read(&super::codec::C::Set(reg), t).result()? {
        Tag::String(s) => match s.strip_prefix('#') {
            Some(tag) => tag_members(reg, tag).unwrap_or_default(),
            None => vec![s],
        },
        Tag::List(_, l) => l.iter().filter_map(Tag::as_str).map(str::to_string).collect(),
        _ => Vec::new(),
    }))
}

/// `RegistryCodecs.homogeneousList` of things that can also be written out: a list, one of them
/// or a #tag.
fn several<T>(reg: &'static str, t: &Tag, one: impl Fn(&Tag) -> DR<T>) -> DR<Vec<T>> {
    match t {
        Tag::List(_, l) => l.iter().map(one).collect(),
        Tag::String(s) if s.starts_with('#') => holders(t, reg)?.0.into_iter().map(|id| one(&Tag::String(id))).collect(),
        t => Ok(vec![one(t)?]),
    }
}

impl Target {
    pub fn named(s: &str) -> Option<Target> {
        Some(match s {
            "this" => Target::This,
            "attacker" => Target::Attacker,
            "direct_attacker" => Target::DirectAttacker,
            "attacking_player" => Target::AttackingPlayer,
            "target_entity" => Target::TargetEntity,
            "interacting_entity" => Target::InteractingEntity,
            _ => return None,
        })
    }
}

fn target(t: &Tag) -> DR<Target> {
    let s = string(t)?;
    Target::named(s).ok_or_else(|| format!("Unknown element name: {s}"))
}

/// The `type` of a dispatched map, checked against a registry's names.
fn dispatch_type(c: &Compound, reg: &str, names: &[&str]) -> DR<String> {
    let id = ident(req(c, "type")?)?;
    match id.strip_prefix("minecraft:") {
        Some(s) if names.contains(&s) => Ok(s.to_string()),
        _ => Err(format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:{reg}]: {id}")),
    }
}

// ---------------------------------------------------------------------------------------
// Conditions.

pub const CONDITION_TYPES: [&str; 20] = [
    "all_of",
    "any_of",
    "damage_source_properties",
    "enchantment_active_check",
    "entity_properties",
    "entity_scores",
    "environment_attribute_check",
    "float_value_check",
    "int_value_check",
    "inverted",
    "killed_by_player",
    "location_check",
    "match_block",
    "match_tool",
    "random_chance",
    "random_chance_with_enchanted_bonus",
    "survives_explosion",
    "table_bonus",
    "time_check",
    "weather_check",
];

/// `LootItemCondition.CODEC` (a holder: a predicate id or an inline condition).
pub fn condition(t: &Tag) -> DR<Cond> {
    if t.as_str().is_some() {
        let id = ident(t)?;
        return if registry_has("predicate", &id) { Ok(Cond::Ref(id)) } else { Err(format!("Failed to get element {id} from registry minecraft:predicate")) };
    }
    direct_condition(t)
}

/// `LootItemCondition.DIRECT_CODEC`: an inline condition.
pub fn direct_condition(t: &Tag) -> DR<Cond> {
    let c = map(t)?;
    let ty = dispatch_type(c, "loot_condition_type", &CONDITION_TYPES)?;
    Ok(match ty.as_str() {
        "all_of" | "any_of" => {
            let terms = several("predicate", req(c, "terms")?, condition)?;
            if ty == "all_of" { Cond::AllOf(terms) } else { Cond::AnyOf(terms) }
        }
        "inverted" => Cond::Inverted(Box::new(condition(req(c, "term")?)?)),
        "random_chance" => Cond::RandomChance(Box::new(float_provider(req(c, "chance")?)?)),
        "random_chance_with_enchanted_bonus" => {
            let chance = float(req(c, "unenchanted_chance")?)?;
            if !(0.0..=1.0).contains(&chance) {
                return Err(format!("Value {chance} outside of range [0.0:1.0]"));
            }
            let with = PerLevel::parse(&tag_json(req(c, "enchanted_chance")?))?;
            Cond::RandomChanceEnchanted { enchantment: enchantment(req(c, "enchantment")?)?, without: chance, with }
        }
        "entity_properties" => {
            let target = target(req(c, "entity")?)?;
            let pred = opt(c, "predicate").map(entity_pred).transpose()?;
            Cond::Entity { target, pred }
        }
        "entity_scores" => {
            let scores = map(req(c, "scores")?)?.0.iter().map(|(k, v)| Ok((k.clone(), int_range(v)?))).collect::<DR<Vec<_>>>()?;
            Cond::Scores { target: target(req(c, "entity")?)?, scores }
        }
        "float_value_check" => Cond::FloatCheck(Box::new(float_provider(req(c, "value")?)?), float_range(req(c, "test")?)?),
        "int_value_check" => Cond::IntCheck(Box::new(int_provider(req(c, "value")?)?), int_range(req(c, "test")?)?),
        "killed_by_player" => Cond::KilledByPlayer,
        "survives_explosion" => Cond::SurvivesExplosion,
        "location_check" => {
            let pred = opt(c, "predicate").map(location).transpose()?.map(Box::new);
            let o = |k| opt(c, k).map(int).transpose().map(|v| v.unwrap_or(0));
            Cond::Location { pred, offset: [o("offsetX")?, o("offsetY")?, o("offsetZ")?] }
        }
        "match_block" => Cond::MatchBlock(block_pred(c)?),
        "match_tool" => Cond::MatchTool(opt(c, "predicate").map(item_pred).transpose()?),
        "table_bonus" => {
            let enchantment = enchantment(req(c, "enchantment")?)?;
            let chances = list(req(c, "chances")?)?.iter().map(float).collect::<DR<Vec<_>>>()?;
            if chances.is_empty() {
                return Err("List must have contents".to_string());
            }
            Cond::TableBonus(enchantment, chances)
        }
        "time_check" => {
            let clock = ident(req(c, "clock")?)?;
            if !registry_has("world_clock", &clock) {
                return Err(format!("Failed to get element {clock} from registry minecraft:world_clock"));
            }
            let period = opt(c, "period").map(|t| t.as_i64().ok_or_else(|| "Not a number".to_string())).transpose()?;
            Cond::Time { clock, period, value: int_range(req(c, "value")?)? }
        }
        "weather_check" => Cond::Weather { raining: opt_bool(c, "raining")?, thundering: opt_bool(c, "thundering")? },
        "damage_source_properties" => Cond::DamageSource(opt(c, "predicate").map(damage_source).transpose()?.map(Box::new)),
        "enchantment_active_check" => Cond::EnchantmentActive(boolean(req(c, "active")?)?),
        _ => {
            let a = env_attribute(req(c, "attribute")?, None)?;
            let value = req(c, "value")?;
            let r = super::env_format::value(a, value);
            Cond::EnvAttribute(a, Val::read(a.def().kind, &r.err.map_or_else(|| r.val.ok_or_else(String::new), Err)?))
        }
    })
}

fn enchantment(t: &Tag) -> DR<String> {
    let id = ident(t)?;
    if element_exists("enchantment", &id) { Ok(id) } else { Err(format!("Failed to get element {id} from registry minecraft:enchantment")) }
}

/// Environment attributes (`EnvironmentAttributes.CODEC`); `convert` names the number
/// type a provider needs ("a float", "an integer").
pub fn env_attribute(t: &Tag, convert: Option<&str>) -> DR<Attr> {
    let r = super::env_format::attribute(t);
    let a = r.val.ok_or_else(|| r.err.unwrap_or_default())?;
    match convert {
        Some(what) if what != "a float" || a.def().kind != Kind::Float => Err(format!("minecraft:{} cannot be converted to {what}", a.def().name)),
        _ => Ok(a),
    }
}

// ---------------------------------------------------------------------------------------
// Number providers.

pub const FLOAT_TYPES: [&str; 28] = [
    "abs",
    "add",
    "avg",
    "ceil",
    "conditional",
    "constant",
    "cos",
    "div",
    "enchantment_level",
    "environment_attribute",
    "floor",
    "from_int",
    "length",
    "max",
    "min",
    "mod",
    "mul",
    "negate",
    "number_dispatcher",
    "pow",
    "round",
    "sin",
    "sqrt",
    "storage",
    "sub",
    "truncate",
    "uniform",
    "weighted_list",
];

pub const INT_TYPES: [&str; 23] = [
    "abs",
    "add",
    "avg",
    "binomial",
    "conditional",
    "constant",
    "div",
    "environment_attribute",
    "floor_div",
    "floor_mod",
    "from_float",
    "max",
    "min",
    "mod",
    "mul",
    "negate",
    "number_dispatcher",
    "pow",
    "score",
    "storage",
    "sub",
    "uniform",
    "weighted_list",
];

/// `ContextFloatProviders.CODEC`: a registry id, a number or a typed provider.
pub fn float_provider(t: &Tag) -> DR<FloatP> {
    if t.as_str().is_some() {
        let id = ident(t)?;
        return if registry_has("context_float_provider", &id) {
            Ok(FloatP::Ref(id))
        } else {
            Err(format!("Failed to get element {id} from registry minecraft:context_float_provider"))
        };
    }
    direct_float(t)
}

/// `ContextFloatProviders.DIRECT_CODEC`: a number or a typed provider.
pub fn direct_float(t: &Tag) -> DR<FloatP> {
    either(float(t).map(FloatP::Const), || typed_float(t))
}

fn typed_float(t: &Tag) -> DR<FloatP> {
    let c = map(t)?;
    let ty = dispatch_type(c, "context_float_provider_type", &FLOAT_TYPES)?;
    let f = |k: &str| float_provider(req(c, k)?).map(Box::new);
    Ok(match ty.as_str() {
        "constant" => FloatP::Const(float(req(c, "value")?)?),
        "uniform" => FloatP::Uniform(f("min")?, f("max")?),
        "abs" | "ceil" | "floor" | "round" | "truncate" | "negate" | "sqrt" | "sin" | "cos" => FloatP::Unary(unary(&ty), f("input")?),
        "sub" | "div" | "mod" => FloatP::Binary(binary(&ty), f("left")?, f("right")?),
        "add" | "mul" | "min" | "max" | "avg" | "length" => {
            let l = several("context_float_provider", req(c, "inputs")?, float_provider)?;
            FloatP::Aggregate(aggregate(&ty), l)
        }
        "pow" => FloatP::Pow(f("base")?, f("exponent")?),
        "conditional" => {
            let on_false = opt(c, "on_false").map(float_provider).transpose()?.unwrap_or(FloatP::Const(0.0));
            FloatP::Conditional(Box::new(condition(req(c, "condition")?)?), f("on_true")?, Box::new(on_false))
        }
        "number_dispatcher" => {
            let cases = list(req(c, "cases")?)?
                .iter()
                .map(|x| {
                    let m = map(x)?;
                    Ok((condition(req(m, "condition")?)?, float_provider(req(m, "value")?)?))
                })
                .collect::<DR<Vec<_>>>()?;
            let d = opt(c, "default").map(float_provider).transpose()?.unwrap_or(FloatP::Const(0.0));
            FloatP::Dispatch(cases, Box::new(d))
        }
        "weighted_list" => FloatP::Weighted(weighted(req(c, "distribution")?, float_provider)?),
        "storage" => {
            let fb = opt(c, "fallback").map(float_provider).transpose()?.unwrap_or(FloatP::Const(0.0));
            FloatP::Storage(stored(c)?, Box::new(fb))
        }
        "from_int" => FloatP::FromInt(Box::new(int_provider(req(c, "input")?)?)),
        "enchantment_level" => {
            FloatP::EnchantmentLevel(Box::new(super::enchant_fx::PerLevel::parse(&super::enchant_fx::tag_json(req(c, "amount")?))?))
        }
        _ => FloatP::EnvAttribute(env_attribute(req(c, "attribute")?, Some("a float"))?),
    })
}

/// `ContextIntProviders.CODEC`.
pub fn int_provider(t: &Tag) -> DR<IntP> {
    if t.as_str().is_some() {
        let id = ident(t)?;
        return if registry_has("context_int_provider", &id) { Ok(IntP::Ref(id)) } else { Err(format!("Failed to get element {id} from registry minecraft:context_int_provider")) };
    }
    direct_int(t)
}

pub fn direct_int(t: &Tag) -> DR<IntP> {
    either(int(t).map(IntP::Const), || typed_int(t))
}

fn typed_int(t: &Tag) -> DR<IntP> {
    let c = map(t)?;
    let ty = dispatch_type(c, "context_int_provider_type", &INT_TYPES)?;
    let f = |k: &str| int_provider(req(c, k)?).map(Box::new);
    Ok(match ty.as_str() {
        "constant" => IntP::Const(int(req(c, "value")?)?),
        "uniform" => IntP::Uniform(f("min")?, f("max")?),
        "binomial" => IntP::Binomial(f("n")?, Box::new(float_provider(req(c, "p")?)?)),
        "abs" | "negate" => IntP::Unary(unary(&ty), f("input")?),
        "sub" | "div" | "mod" | "floor_div" | "floor_mod" => IntP::Binary(binary(&ty), f("left")?, f("right")?),
        "add" | "mul" | "min" | "max" | "avg" => {
            let l = several("context_int_provider", req(c, "inputs")?, int_provider)?;
            IntP::Aggregate(aggregate(&ty), l)
        }
        "pow" => IntP::Pow(f("base")?, f("exponent")?),
        "conditional" => {
            let on_false = opt(c, "on_false").map(int_provider).transpose()?.unwrap_or(IntP::Const(0));
            IntP::Conditional(Box::new(condition(req(c, "condition")?)?), f("on_true")?, Box::new(on_false))
        }
        "number_dispatcher" => {
            let cases = list(req(c, "cases")?)?
                .iter()
                .map(|x| {
                    let m = map(x)?;
                    Ok((condition(req(m, "condition")?)?, int_provider(req(m, "value")?)?))
                })
                .collect::<DR<Vec<_>>>()?;
            let d = opt(c, "default").map(int_provider).transpose()?.unwrap_or(IntP::Const(0));
            IntP::Dispatch(cases, Box::new(d))
        }
        "weighted_list" => IntP::Weighted(weighted(req(c, "distribution")?, int_provider)?),
        "storage" => {
            let fb = opt(c, "fallback").map(int_provider).transpose()?.unwrap_or(IntP::Const(0));
            IntP::Storage(stored(c)?, Box::new(fb))
        }
        "score" => {
            let holder = score_holder(req(c, "target")?)?;
            let score = string(req(c, "score")?)?.to_string();
            let fb = opt(c, "fallback").map(int_provider).transpose()?.unwrap_or(IntP::Const(0));
            IntP::Score(holder, score, Box::new(fb))
        }
        "from_float" => IntP::FromFloat(Box::new(float_provider(req(c, "input")?)?)),
        // (No attribute converts to an integer, so this one never gets past its mistake.)
        _ => return Err(env_attribute(req(c, "attribute")?, Some("an integer")).err().unwrap_or_default()),
    })
}

fn unary(ty: &str) -> Unary {
    match ty {
        "abs" => Unary::Abs,
        "ceil" => Unary::Ceil,
        "floor" => Unary::Floor,
        "round" => Unary::Round,
        "truncate" => Unary::Trunc,
        "sqrt" => Unary::Sqrt,
        "sin" => Unary::Sin,
        "cos" => Unary::Cos,
        _ => Unary::Negate,
    }
}

fn binary(ty: &str) -> Binary {
    match ty {
        "sub" => Binary::Sub,
        "div" => Binary::Div,
        "floor_div" => Binary::FloorDiv,
        "floor_mod" => Binary::FloorMod,
        _ => Binary::Mod,
    }
}

fn aggregate(ty: &str) -> Aggregate {
    match ty {
        "add" => Aggregate::Sum,
        "mul" => Aggregate::Product,
        "min" => Aggregate::Min,
        "max" => Aggregate::Max,
        "avg" => Aggregate::Avg,
        _ => Aggregate::Length,
    }
}

/// `WeightedList.nonEmptyCodec`: `[{data, weight}]`.
fn weighted<T>(t: &Tag, f: fn(&Tag) -> DR<T>) -> DR<Vec<(T, i32)>> {
    let l = list(t)?;
    if l.is_empty() {
        return Err("Weighted list must contain at least one entry with non-zero weight".to_string());
    }
    l.iter()
        .map(|x| {
            let m = map(x)?;
            let w = int(req(m, "weight")?)?;
            if w < 0 {
                return Err(format!("Value must be non-negative: {w}"));
            }
            Ok((f(req(m, "data")?)?, w))
        })
        .collect()
}

fn stored(c: &Compound) -> DR<Stored> {
    let storage = ident(req(c, "storage")?)?;
    let p = string(req(c, "path")?)?;
    let mut r = crate::command::reader::Reader::new(p);
    let path = crate::command::args::stored_path(&mut r).map_err(|e| format!("Failed to parse path {p}: {}", super::component_format::syntax_message(&e)))?;
    Ok(Stored { storage, path })
}

/// `ScoreboardNameProviders.CODEC`: an entity target, or `fixed` / `context` providers.
fn score_holder(t: &Tag) -> DR<ScoreHolder> {
    either(target(t).map(ScoreHolder::Context), || {
        let c = map(t)?;
        let ty = dispatch_type(c, "loot_score_provider_type", &["fixed", "context"])?;
        Ok(if ty == "fixed" { ScoreHolder::Fixed(string(req(c, "name")?)?.into()) } else { ScoreHolder::Context(target(req(c, "target")?)?) })
    })
}

pub fn int_range(t: &Tag) -> DR<IntRange> {
    either(int_provider(t).map(|p| IntRange::Point(Box::new(p))), || {
        let c = map(t)?;
        let min = opt(c, "min").map(int_provider).transpose()?.map(Box::new);
        let max = opt(c, "max").map(int_provider).transpose()?.map(Box::new);
        Ok(IntRange::Line(min, max))
    })
}

pub fn float_range(t: &Tag) -> DR<FloatRange> {
    either(float_provider(t).map(|p| FloatRange::Point(Box::new(p))), || {
        let c = map(t)?;
        let min = opt(c, "min").map(float_provider).transpose()?.map(Box::new);
        let max = opt(c, "max").map(float_provider).transpose()?.map(Box::new);
        Ok(FloatRange::Line(min, max))
    })
}

// ---------------------------------------------------------------------------------------
// Entity predicates.

pub const SUB_PREDICATES: [&str; 25] = [
    "components",
    "distance",
    "effects",
    "entity_tags",
    "entity_type",
    "equipment",
    "flags",
    "location",
    "movement",
    "movement_affected_by",
    "nbt",
    "passenger",
    "periodic_tick",
    "predicates",
    "slots",
    "stepping_on",
    "targeted_entity",
    "team",
    "type_specific/cube_mob",
    "type_specific/fishing_hook",
    "type_specific/lightning",
    "type_specific/player",
    "type_specific/raider",
    "type_specific/sheep",
    "vehicle",
];

/// `EntityPredicate`: a map from sub-predicate types to their values.
pub fn entity_pred(t: &Tag) -> DR<EntityPred> {
    entity(&predicate_format::entity(t).result()?)
}

/// The readers below take what `predicate_format` let through.
fn entity(t: &Tag) -> DR<EntityPred> {
    let mut parts = map(t)?.0.iter().map(|(k, v)| sub_predicate(k.trim_start_matches("minecraft:"), v)).collect::<DR<Vec<_>>>()?;
    // Vanilla tests the type first and other entities and NBT last.
    parts.sort_by_key(order);
    Ok(EntityPred { parts })
}

/// `DistancePredicate`.
pub fn distance(t: &Tag) -> DR<Distance> {
    distances(&predicate_format::distance(t).result()?)
}

fn distances(v: &Tag) -> DR<Distance> {
    let c = map(v)?;
    Ok(Distance { x: opt_bounds(c, "x")?, y: opt_bounds(c, "y")?, z: opt_bounds(c, "z")?, horizontal: opt_bounds(c, "horizontal")?, absolute: opt_bounds(c, "absolute")? })
}

/// `MobEffectsPredicate`: effect id -> what its instance must be like.
pub fn effects(t: &Tag) -> DR<Vec<(String, EffectPred)>> {
    effect_tests(&predicate_format::effects(t).result()?)
}

fn effect_tests(v: &Tag) -> DR<Vec<(String, EffectPred)>> {
    let one = |(id, x): &(String, Tag)| {
        let m = map(x)?;
        Ok((id.clone(), EffectPred { amplifier: opt_bounds(m, "amplifier")?, duration: opt_bounds(m, "duration")?, ambient: opt_bool(m, "ambient")?, visible: opt_bool(m, "visible")? }))
    };
    map(v)?.0.iter().map(one).collect()
}

/// `DamageSourcePredicate`: damage type tags, the entities behind the damage.
#[derive(Clone, Debug, Default)]
pub struct DmgSrcPred {
    /// (damage types, whether the type must be one of them)
    pub tags: Vec<(Holders, bool)>,
    pub direct: Option<EntityPred>,
    pub source: Option<EntityPred>,
    pub is_direct: Option<bool>,
}

pub fn damage_source(t: &Tag) -> DR<DmgSrcPred> {
    source_test(&predicate_format::damage_source(t).result()?)
}

fn source_test(v: &Tag) -> DR<DmgSrcPred> {
    let c = map(v)?;
    let tags = match opt(c, "tags") {
        Some(l) => list(l)?
            .iter()
            .map(|t| {
                let m = map(t)?;
                Ok((holders(req(m, "id")?, "damage_type")?, boolean(req(m, "expected")?)?))
            })
            .collect::<DR<Vec<_>>>()?,
        None => Vec::new(),
    };
    Ok(DmgSrcPred {
        tags,
        direct: opt(c, "direct_entity").map(entity).transpose()?,
        source: opt(c, "source_entity").map(entity).transpose()?,
        is_direct: opt_bool(c, "is_direct")?,
    })
}

/// `DamagePredicate`: how much damage, from whom, whether a shield took it.
#[derive(Clone, Debug, Default)]
pub struct DamagePred {
    pub dealt: Bounds,
    pub taken: Bounds,
    pub source: Option<EntityPred>,
    pub blocked: Option<bool>,
    pub ty: Option<DmgSrcPred>,
}

pub fn damage(t: &Tag) -> DR<DamagePred> {
    let t = predicate_format::damage(t).result()?;
    let c = map(&t)?;
    Ok(DamagePred {
        dealt: opt_bounds(c, "dealt")?,
        taken: opt_bounds(c, "taken")?,
        source: opt(c, "source_entity").map(entity).transpose()?,
        blocked: opt_bool(c, "blocked")?,
        ty: opt(c, "type").map(source_test).transpose()?,
    })
}

/// `RegistryCodecs.holderSet` of registry `reg` (`"#tag"`, a list of ids, or one id).
pub fn holder_set(t: &Tag, reg: &'static str) -> DR<Holders> {
    holders(t, reg)
}

/// `StatePropertiesPredicate` (the value of a `state` field).
pub fn state_properties(t: &Tag) -> DR<Vec<(String, StateMatch)>> {
    state_tests(&predicate_format::state(t).result()?)
}

fn order(p: &EPart) -> i32 {
    match p {
        EPart::Type(_) => -1,
        EPart::Vehicle(_) | EPart::Passenger(_) | EPart::Targeted(_) | EPart::Lightning { .. } | EPart::Player(_) => 1,
        EPart::Nbt(_) => 2,
        _ => 0,
    }
}

fn sub_predicate(ty: &str, v: &Tag) -> DR<EPart> {
    Ok(match ty {
        "entity_type" => EPart::Type(holders(v, "entity_type")?),
        "location" => EPart::Location(Box::new(place(v)?)),
        "stepping_on" => EPart::SteppingOn(Box::new(place(v)?)),
        "movement_affected_by" => EPart::MovementAffectedBy(Box::new(place(v)?)),
        "distance" => EPart::Distance(distances(v)?),
        "movement" => {
            let c = map(v)?;
            let keys = ["x", "y", "z", "speed", "horizontal_speed", "vertical_speed", "fall_distance"];
            let mut b = [Bounds::default(); 7];
            for (i, k) in keys.iter().enumerate() {
                b[i] = opt_bounds(c, k)?;
            }
            EPart::Movement(Box::new(b))
        }
        "effects" => EPart::Effects(effect_tests(v)?),
        "nbt" => EPart::Nbt(nbt_compound(v)?),
        "flags" => {
            let c = map(v)?;
            let keys = [
                ("is_on_ground", Flag::OnGround),
                ("is_on_fire", Flag::OnFire),
                ("is_sneaking", Flag::Sneaking),
                ("is_sprinting", Flag::Sprinting),
                ("is_swimming", Flag::Swimming),
                ("is_flying", Flag::Flying),
                ("is_baby", Flag::Baby),
                ("is_in_water", Flag::InWater),
                ("is_fall_flying", Flag::FallFlying),
            ];
            let mut out = Vec::new();
            for (k, f) in keys {
                if let Some(b) = opt_bool(c, k)? {
                    out.push((f, b));
                }
            }
            EPart::Flags(out)
        }
        "equipment" => {
            let c = map(v)?;
            let slots = [("head", 103), ("chest", 102), ("legs", 101), ("feet", 100), ("body", 105), ("saddle", 106), ("mainhand", 98), ("offhand", 99)];
            let mut out = Vec::new();
            for (k, n) in slots {
                if let Some(x) = opt(c, k) {
                    out.push((n, item_test(x)?));
                }
            }
            EPart::Equipment(out)
        }
        "periodic_tick" => EPart::Periodic(int(v)?),
        "vehicle" => EPart::Vehicle(Box::new(entity(v)?)),
        "passenger" => EPart::Passenger(Box::new(entity(v)?)),
        "targeted_entity" => EPart::Targeted(Box::new(entity(v)?)),
        "team" => EPart::Team(string(v)?.to_string()),
        "slots" => EPart::Slots(slots(v)?),
        "components" => EPart::Components(map(v)?.clone()),
        "predicates" => EPart::PartialComponents(comp_preds(v)?),
        "entity_tags" => {
            let c = map(v)?;
            let l = |k: &str| -> DR<Option<Vec<Arc<str>>>> { opt(c, k).map(|x| list(x)?.iter().map(|s| string(s).map(Arc::from)).collect()).transpose() };
            EPart::Tags { any: l("any_of")?, all: l("all_of")?, none: l("none_of")? }
        }
        "type_specific/player" => EPart::Player(Box::new(player_pred(v)?)),
        "type_specific/sheep" => EPart::Sheep(opt_bool(map(v)?, "sheared")?),
        "type_specific/cube_mob" => EPart::CubeMob(opt_bounds(map(v)?, "size")?),
        "type_specific/raider" => {
            let c = map(v)?;
            EPart::Raider { has_raid: opt_bool(c, "has_raid")?.unwrap_or(false), captain: opt_bool(c, "is_captain")?.unwrap_or(false) }
        }
        "type_specific/fishing_hook" => EPart::FishingHook(opt_bool(map(v)?, "in_open_water")?),
        _ => {
            let c = map(v)?;
            EPart::Lightning { fire: opt_bounds(c, "blocks_set_on_fire")?, struck: opt(c, "entity_struck").map(|x| entity(x).map(Box::new)).transpose()? }
        }
    })
}

/// `TagParser.LENIENT_CODEC`: a compound, or a string of SNBT.
fn nbt_compound(t: &Tag) -> DR<Compound> {
    match t {
        Tag::Compound(c) => Ok(c.clone()),
        Tag::String(s) => match snbt::parse_str(s) {
            Ok(Tag::Compound(c)) => Ok(c),
            Ok(_) => Err(format!("Expected compound tag: {s}")),
            Err(e) => Err(e.msg().to_plain()),
        },
        _ => Err(format!("Not a map: {}", show(t))),
    }
}

fn slots(t: &Tag) -> DR<Vec<(Vec<i32>, ItemPred)>> {
    let c = map(t)?;
    c.0.iter()
        .map(|(k, v)| {
            let range = crate::command::args::slot_range(k).ok_or_else(|| format!("Unknown slot range: {k}"))?;
            Ok((range, item_test(v)?))
        })
        .collect()
}

fn player_pred(t: &Tag) -> DR<PlayerPred> {
    let c = map(t)?;
    let mut p = PlayerPred { level: opt_bounds(c, "level")?, ..Default::default() };
    if let Some(f) = opt(c, "food") {
        let m = map(f)?;
        p.food = opt_bounds(m, "level")?;
        p.saturation = opt_bounds(m, "saturation")?;
    }
    if let Some(g) = opt(c, "gamemode") {
        let modes = list(g)?
            .iter()
            .map(|x| {
                let s = string(x)?;
                ["survival", "creative", "adventure", "spectator"].iter().position(|m| *m == s).map(|i| i as u8).ok_or_else(|| format!("Unknown element name: {s}"))
            })
            .collect::<DR<Vec<_>>>()?;
        p.gamemodes = Some(modes);
    }
    if let Some(s) = opt(c, "stats") {
        p.stats = list(s)?
            .iter()
            .map(|s| {
                let c = map(s)?;
                let text = |k: &str| string(opt(c, k).ok_or_else(|| format!("No key {k}"))?);
                let (ty, of) = (text("type")?, text("stat")?);
                let stat = crate::game::stats::Stat::parse(ty, of).ok_or_else(|| format!("Unknown statistic: {ty} {of}"))?;
                Ok((stat, opt_bounds(c, "value")?))
            })
            .collect::<DR<Vec<_>>>()?;
    }
    if let Some(r) = opt(c, "recipes") {
        p.recipes = map(r)?.0.iter().map(|(k, v)| Ok((full(k), boolean(v)?))).collect::<DR<Vec<_>>>()?;
    }
    if let Some(a) = opt(c, "advancements") {
        p.advancements = map(a)?
            .0
            .iter()
            .map(|(k, v)| {
                let check = either(boolean(v).map(AdvCheck::Done), || {
                    Ok(AdvCheck::Criteria(map(v)?.0.iter().map(|(n, b)| Ok((n.clone(), boolean(b)?))).collect::<DR<Vec<_>>>()?))
                })?;
                Ok((full(k), check))
            })
            .collect::<DR<Vec<_>>>()?;
    }
    if let Some(l) = opt(c, "looking_at") {
        p.looking_at = Some(entity(l)?);
    }
    if let Some(i) = opt(c, "input") {
        let m = map(i)?;
        for (n, k) in ["forward", "backward", "left", "right", "jump", "sneak", "sprint"].iter().enumerate() {
            if let Some(b) = opt_bool(m, k)? {
                p.input.push((n, b));
            }
        }
    }
    Ok(p)
}

// ---------------------------------------------------------------------------------------
// Locations, blocks, fluids, items.

pub fn location(t: &Tag) -> DR<LocPred> {
    place(&predicate_format::location(t).result()?)
}

fn place(t: &Tag) -> DR<LocPred> {
    let c = map(t)?;
    let mut l = LocPred::default();
    if let Some(p) = opt(c, "position") {
        let m = map(p)?;
        l.x = opt_bounds(m, "x")?;
        l.y = opt_bounds(m, "y")?;
        l.z = opt_bounds(m, "z")?;
    }
    l.biomes = opt(c, "biomes").map(|x| holders(x, "worldgen/biome")).transpose()?;
    l.structures = opt(c, "structures").map(|x| holders(x, "worldgen/structure")).transpose()?;
    l.dimension = opt(c, "dimension").map(ident).transpose()?;
    l.smokey = opt_bool(c, "smokey")?;
    if let Some(x) = opt(c, "light") {
        l.light = Some(opt_bounds(map(x)?, "light")?);
    }
    l.block = opt(c, "block").map(|x| map(x).and_then(block_pred)).transpose()?;
    if let Some(x) = opt(c, "fluid") {
        let m = map(x)?;
        l.fluid = Some(FluidPred { fluids: opt(m, "fluids").map(|f| holders(f, "fluid")).transpose()?, state: state_props(m)? });
    }
    l.can_see_sky = opt_bool(c, "can_see_sky")?;
    Ok(l)
}

fn state_props(c: &Compound) -> DR<Vec<(String, StateMatch)>> {
    opt(c, "state").map_or(Ok(Vec::new()), state_tests)
}

fn state_tests(t: &Tag) -> DR<Vec<(String, StateMatch)>> {
    let text = |c: &Compound, k: &str| c.str(k).map(str::to_string);
    let one = |(k, v): &(String, Tag)| {
        Ok((k.clone(), match v {
            Tag::Compound(r) => StateMatch::Range(text(r, "min"), text(r, "max")),
            _ => StateMatch::Exact(string(v)?.to_string()),
        }))
    };
    map(t)?.0.iter().map(one).collect()
}

/// `BlockPredicate.MAP_CODEC` (fields of the given map).
pub fn block_pred(c: &Compound) -> DR<BlockPred> {
    Ok(BlockPred {
        blocks: opt(c, "blocks").map(|x| holders(x, "block")).transpose()?,
        state: state_props(c)?,
        nbt: opt(c, "nbt").map(nbt_compound).transpose()?,
        components: opt(c, "components").map(|x| map(x).cloned()).transpose()?,
        partial: opt(c, "predicates").map(comp_preds).transpose()?.unwrap_or_default(),
    })
}

/// `ItemPredicate`.
pub fn item_pred(t: &Tag) -> DR<ItemPred> {
    item_test(&component_format::item_like(t).result()?)
}

fn item_test(t: &Tag) -> DR<ItemPred> {
    let c = map(t)?;
    Ok(ItemPred {
        items: opt(c, "items").map(|x| holders(x, "item")).transpose()?,
        count: opt_bounds(c, "count")?,
        components: opt(c, "components").map(|x| map(x).cloned()).transpose()?,
        partial: opt(c, "predicates").map(comp_preds).transpose()?.unwrap_or_default(),
    })
}

/// The tests of a `predicates` object that `component_format` has read.
fn comp_preds(t: &Tag) -> DR<Vec<CompPred>> {
    let test = |(k, v): &(String, Tag)| {
        let ty = k.strip_prefix("minecraft:").unwrap_or(k);
        CompPred { ty: ty.to_string(), value: super::component_tests::ready(ty, v.clone()) }
    };
    Ok(map(t)?.0.iter().map(test).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Tag {
        snbt::parse_str(s).unwrap()
    }

    #[test]
    fn an_entry_is_read_once_for_each_load_of_the_data_packs() {
        let put = |chance: Option<f32>| {
            let mut p = packs().write();
            match chance {
                Some(c) => p.insert("predicate/read_once:a".into(), snbt::parse_str(&format!("{{type:random_chance,chance:{c}}}")).unwrap()),
                None => p.remove("predicate/read_once:a"),
            };
        };
        let loaded = || PACKS_LOAD.fetch_add(1, Relaxed);
        let chance = || match CONDITIONS.get("read_once:a").as_deref() {
            Some(Cond::RandomChance(p)) => Some(format!("{p:?}")),
            _ => None,
        };
        assert_eq!(chance(), None);
        put(Some(0.25));
        loaded();
        let first = chance();
        assert!(first.is_some());
        put(Some(0.5));
        loaded();
        assert!(chance().is_some_and(|c| Some(c) != first));
        put(None);
        loaded();
        assert_eq!(chance(), None);
    }

    #[test]
    fn decodes_and_reports_like_vanilla() {
        assert!(matches!(direct_condition(&parse("{type:\"minecraft:weather_check\",raining:0b}")), Ok(Cond::Weather { raining: Some(false), .. })));
        assert_eq!(direct_condition(&parse("{}")).unwrap_err(), "No key type in MapLike[{}]");
        assert_eq!(direct_condition(&parse("{type:\"minecraft:nope\"}")).unwrap_err(), "Unknown registry key in ResourceKey[minecraft:root / minecraft:loot_condition_type]: minecraft:nope");
        assert_eq!(
            direct_condition(&parse("{type:\"minecraft:random_chance\",chance:{type:\"minecraft:nope\"}}")).unwrap_err(),
            "Failed to parse either. First: Not a number; Second: Unknown registry key in ResourceKey[minecraft:root / minecraft:context_float_provider_type]: minecraft:nope"
        );
        assert_eq!(direct_condition(&parse("{type:\"minecraft:entity_properties\",entity:\"nobody\"}")).unwrap_err(), "Unknown element name: nobody");
        assert!(direct_float(&parse("{type:\"minecraft:uniform\",min:1,max:2}")).is_ok());
        assert!(matches!(int_provider(&parse("\"minecraft:compostable/low\"")), Ok(IntP::Ref(_))));
    }
}
