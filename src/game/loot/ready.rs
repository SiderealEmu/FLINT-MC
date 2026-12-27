//! Loot tables, item modifiers and predicates made ready to use: a file is read once, with the
//! items, blocks, enchantments and tags it names looked up, and rolled from there. Every block
//! that breaks and every mob that dies rolls one, and an explosion hundreds at once.

use super::*;
use crate::data::items::Bits;
use crate::game::component_tests;
use crate::game::contents::Holds;
use crate::game::predicate::{self, Cond as Asked, FloatP, IntP, ItemPred};
use parking_lot::RwLock;
use rustc_hash::{FxBuildHasher, FxHashMap};
use smallvec::SmallVec;
use std::sync::atomic::{AtomicU64, Ordering};

// ---------- files by their id ----------

/// How many times the packs' files were changed.
static PACKS: AtomicU64 = AtomicU64::new(0);

/// The packs' files, or the tags they name, are other ones now.
pub(super) fn forget() {
    PACKS.fetch_add(1, Ordering::AcqRel);
}

/// What the files were read with: another one of these, and they have to be read again.
#[derive(Clone, Copy, PartialEq)]
pub struct Age {
    packs: u64,
    tags: u64,
    /// The plugins' changes to loot, and what else plugins added (fixed while a server runs).
    changes: usize,
    content: usize,
}

impl Age {
    pub fn now() -> Age {
        Age {
            packs: PACKS.load(Ordering::Acquire),
            tags: items::overlay_load(),
            changes: crate::plugin::loot::get().as_ptr() as usize,
            content: crate::plugin::content::get().map_or(0, |r| std::ptr::from_ref(r) as usize),
        }
    }
}

/// The files of one folder that were asked for.
pub(super) struct Files<T: 'static> {
    folder: &'static str,
    read: fn(&Value) -> T,
    known: RwLock<(Age, FxHashMap<Box<str>, Arc<T>>)>,
}

pub(super) static TABLES: Files<Table> = Files::new("loot_table", Table::of);
static MODIFIERS: Files<Steps> = Files::new("item_modifier", Steps::of);
static PREDICATES: Files<Cond> = Files::new("predicate", Cond::of);

impl<T> Files<T> {
    const fn new(folder: &'static str, read: fn(&Value) -> T) -> Files<T> {
        Files { folder, read, known: RwLock::new((Age { packs: 0, tags: 0, changes: 0, content: 0 }, FxHashMap::with_hasher(FxBuildHasher))) }
    }

    fn get(&self, name: &str) -> Option<Arc<T>> {
        let (age, id) = (Age::now(), strip(name));
        {
            let known = self.known.read();
            if known.0 == age {
                if let Some(t) = known.1.get(id) {
                    return Some(t.clone());
                }
            }
        }
        let made = Arc::new((self.read)(&*load(self.folder, name)?));
        let mut known = self.known.write();
        if known.0 != age {
            *known = (age, FxHashMap::default());
        }
        known.1.insert(id.into(), made.clone());
        Some(made)
    }

    /// Go on with a file by its id, or with all that a #tag names. One that names itself is
    /// passed over ("Detected infinite loop in loot tables").
    pub(super) fn with(&self, name: &str, ctx: &Ctx, f: &mut dyn FnMut(&T)) {
        if let Some(tag) = name.strip_prefix('#') {
            for id in registry_tag(self.folder, tag).unwrap_or_default() {
                self.with(&id, ctx, f);
            }
            return;
        }
        let Some(t) = self.get(name) else { return };
        let this = Arc::as_ptr(&t) as usize;
        if ctx.inside.borrow().contains(&this) {
            log::warn!("Detected infinite loop in {} {name}", self.folder.replace('_', " "));
            return;
        }
        ctx.inside.borrow_mut().push(this);
        f(&t);
        ctx.inside.borrow_mut().pop();
    }
}

/// Several of something (`HolderSet`): a #tag, one, or a list of them, each written out or
/// named.
fn each<T>(folder: &str, v: &Value, read: impl Fn(&Value) -> T) -> Box<[T]> {
    match v {
        Value::Null => Box::default(),
        Value::Array(l) => l.iter().map(read).collect(),
        Value::String(s) if s.starts_with('#') => registry_tag(folder, &s[1..]).unwrap_or_default().into_iter().map(|id| read(&Value::String(id))).collect(),
        one => Box::new([read(one)]),
    }
}

// ---------- tables ----------

/// Where a table, a pool or an entry puts its items, one at a time: each goes through all the
/// modifiers around it before the next is drawn (`LootItemFunction.decorate`).
pub(super) type Out<'o> = &'o mut dyn FnMut(Rolled);

pub(super) struct Table {
    /// The random sequence it draws from.
    sequence: Option<Box<str>>,
    pools: Box<[Pool]>,
    then: Steps,
}

struct Pool {
    when: Conds,
    rolls: Int,
    bonus: Float,
    entries: Box<[Entry]>,
    then: Steps,
}

/// `modifier` and `functions` of a table, a pool or an entry, in that order. Empty stacks go on
/// like any other: the functions after them still draw their numbers.
fn decoration(v: &Value) -> Steps {
    let mut steps = Vec::new();
    Steps::read(&v["modifier"], &mut steps);
    Steps::read(&v["functions"], &mut steps);
    Steps(steps.into())
}

impl Table {
    pub(super) fn of(t: &Value) -> Table {
        let pool = |p: &Value| Pool { when: conditions(p), rolls: Int::of(&p["rolls"]), bonus: Float::of(&p["bonus_rolls"]), entries: entries(&p["entries"]), then: decoration(p) };
        Table { sequence: t["random_sequence"].as_str().map(Into::into), pools: arr(&t["pools"]).iter().map(pool).collect(), then: decoration(t) }
    }

    /// A roll that begins with this table.
    pub(super) fn roll(&self, ctx: &Ctx) -> Vec<ItemStack> {
        let mut out = Vec::new();
        ctx.random.begin_at(self.sequence.as_deref());
        self.give(ctx, &mut |s| split_stack(s, ctx.keep_empty, &mut out));
        out
    }

    fn give(&self, ctx: &Ctx, out: Out) {
        for pool in &self.pools {
            if !hold(&pool.when, ctx) {
                continue;
            }
            // `rolls.getInt`: a uniform count is a whole number in [min, max] (a float draw
            // rounded down would never reach max: a 0-1 pool would never roll).
            let rolls = pool.rolls.get(ctx) + (pool.bonus.get(ctx) * ctx.luck).floor() as i32;
            for _ in 0..rolls {
                pool.roll(ctx, &mut |s| out(self.then.run(ctx, pool.then.run(ctx, s))));
            }
        }
    }
}

impl Pool {
    /// Expand composite entries, then pick one by weight.
    fn roll(&self, ctx: &Ctx, out: Out) {
        let mut cands = Cands::new();
        for e in &self.entries {
            e.expand(ctx, &mut |c| cands.push(c));
        }
        // Entries that weigh nothing drop out.
        cands.retain(|c| c.entry.weight(ctx) > 0);
        let pick = match &cands[..] {
            [] => return,
            [one] => one,
            all => {
                let mut r = ctx.random.below(all.iter().map(|c| c.entry.weight(ctx)).sum());
                let chosen = all.iter().find(|c| {
                    let w = c.entry.weight(ctx);
                    let here = r < w;
                    r = r.wrapping_sub(w);
                    here
                });
                chosen.unwrap_or(&all[0])
            }
        };
        pick.give(ctx, out);
    }
}

pub(super) struct Entry {
    when: Conds,
    kind: Kind,
    weight: f32,
    quality: f32,
    then: Steps,
}

enum Kind {
    /// `alternatives`: the first whose conditions hold.
    First(Box<[Entry]>),
    /// `group`
    All(Box<[Entry]>),
    /// `sequence`: until one's conditions fail.
    InTurn(Box<[Entry]>),
    Item(u16),
    /// Each of the tables is rolled, or with `expand` one of them.
    Tables(Box<[TableRef]>, bool),
    /// The items of a tag: all, or one.
    Tag(Box<[u16]>, bool),
    /// A slot source.
    Slots(Value),
    /// A cracked decorated pot drops its sherds (vanilla `DecoratedPotBlock.getDrops`: left,
    /// back, front, right; sides without one drop nothing).
    Sherds,
    /// What is in a shulker box (`ShulkerBoxBlock.getDrops`).
    Contents,
    /// `empty`, and what there is not.
    Nothing,
}

enum TableRef {
    Named(Box<str>),
    Inline(Box<Table>),
}

impl TableRef {
    fn of(t: &Value) -> TableRef {
        match t {
            Value::String(name) => TableRef::Named(name.as_str().into()),
            t => TableRef::Inline(Box::new(Table::of(t))),
        }
    }

    fn give(&self, ctx: &Ctx, out: Out) {
        match self {
            TableRef::Named(name) => TABLES.with(name, ctx, &mut |t| t.give(ctx, out)),
            TableRef::Inline(t) => t.give(ctx, out),
        }
    }
}

/// An entry that can be picked; of one that is `expand`ed, one of its items or tables.
#[derive(Clone, Copy)]
pub(super) struct Cand<'a> {
    entry: &'a Entry,
    one: One<'a>,
}

#[derive(Clone, Copy)]
enum One<'a> {
    Whole,
    Item(u16),
    Table(&'a TableRef),
}

pub(super) type Cands<'a> = SmallVec<[Cand<'a>; 8]>;

pub(super) fn entries(v: &Value) -> Box<[Entry]> {
    arr(v).iter().map(Entry::of).collect()
}

impl Entry {
    fn of(e: &Value) -> Entry {
        let expand = e["expand"].as_bool() == Some(true);
        let kind = match strip(e["type"].as_str().unwrap_or("")) {
            "alternatives" => Kind::First(entries(&e["children"])),
            "group" => Kind::All(entries(&e["children"])),
            "sequence" => Kind::InTurn(entries(&e["children"])),
            "item" => e["name"].as_str().and_then(items::item_id).map_or(Kind::Nothing, Kind::Item),
            "loot_table" => Kind::Tables(each("loot_table", &e["value"], TableRef::of), expand),
            "tag" => Kind::Tag(tag_members(e).into(), expand),
            "slots" => Kind::Slots(e["slot_source"].clone()),
            "dynamic" => match strip(e["name"].as_str().unwrap_or("")) {
                "sherds" => Kind::Sherds,
                "contents" => Kind::Contents,
                _ => Kind::Nothing,
            },
            _ => Kind::Nothing,
        };
        let number = |k: &str, or: f64| e[k].as_f64().unwrap_or(or) as i32 as f32;
        Entry { when: conditions(e), kind, weight: number("weight", 1.0), quality: number("quality", 0.0), then: decoration(e) }
    }

    /// `LootPoolSingletonContainer.getWeight`: floor(weight + quality * luck).
    fn weight(&self, ctx: &Ctx) -> usize {
        (self.weight + self.quality * ctx.luck).floor().max(0.0) as usize
    }

    /// Vanilla `LootPoolEntryContainer.expand`: returns false when the entry's conditions fail.
    /// (Contents of an item are made one after the other: the chance of an entry's condition
    /// comes after the items before it.)
    pub(super) fn expand<'a, F: FnMut(Cand<'a>)>(&'a self, ctx: &Ctx, found: &mut F) -> bool {
        if !hold(&self.when, ctx) {
            return false;
        }
        match &self.kind {
            Kind::First(l) => return l.iter().any(|c| c.expand(ctx, found)),
            Kind::All(l) => l.iter().for_each(|c| {
                c.expand(ctx, found);
            }),
            Kind::InTurn(l) => return l.iter().all(|c| c.expand(ctx, found)),
            // Each item in the tag is a candidate of its own, with the entry's weight.
            Kind::Tag(l, true) => l.iter().for_each(|&i| found(Cand { entry: self, one: One::Item(i) })),
            Kind::Tables(l, true) => l.iter().for_each(|t| found(Cand { entry: self, one: One::Table(t) })),
            _ => found(Cand { entry: self, one: One::Whole }),
        }
        true
    }

    fn produce(&self, ctx: &Ctx, out: Out) {
        match &self.kind {
            Kind::Item(id) => out(Rolled::of(*id)),
            Kind::Tables(l, _) => l.iter().for_each(|t| t.give(ctx, out)),
            Kind::Tag(l, _) => l.iter().for_each(|&i| out(Rolled::of(i))),
            Kind::Slots(source) => {
                for s in ctx.world.map(|w| w.slots(source)).unwrap_or_default() {
                    if !s.is_empty() {
                        out(Rolled::new(s));
                    }
                }
            }
            Kind::Sherds => {
                let Some(Tag::Compound(s)) = ctx.block_entity.and_then(|be| be.get("sherds")) else { return };
                for side in ["left", "back", "front", "right"] {
                    match s.get(side) {
                        Some(Tag::String(id)) => items::item_id(id).into_iter().for_each(|i| out(Rolled::of(i))),
                        Some(Tag::Compound(c)) => out(Rolled::new(ItemStack::from_nbt(c))),
                        _ => {}
                    }
                }
            }
            Kind::Contents => {
                let shulker_box = ctx.block_state.is_some_and(|s| blocks::registry().block_of(s).name.ends_with("shulker_box"));
                if let Some(be) = ctx.block_entity.filter(|_| shulker_box) {
                    crate::game::container::read_items(be.list("Items"), 27).into_iter().for_each(|s| out(Rolled::new(s)));
                }
            }
            Kind::First(_) | Kind::All(_) | Kind::InTurn(_) | Kind::Nothing => {}
        }
    }
}

impl Cand<'_> {
    /// `LootPoolEntry.createItemStack`.
    pub(super) fn give(&self, ctx: &Ctx, out: Out) {
        let out = &mut |r: Rolled| out(self.entry.then.run(ctx, r));
        match self.one {
            One::Item(id) => out(Rolled::of(id)),
            One::Table(t) => t.give(ctx, out),
            One::Whole => self.entry.produce(ctx, out),
        }
    }
}

// ---------- conditions ----------

/// Conditions that all have to hold.
type Conds = Box<[Cond]>;

fn hold(all: &[Cond], ctx: &Ctx) -> bool {
    all.iter().all(|c| c.holds(ctx))
}

/// The `condition` (one or a list) / `conditions` of a pool, an entry or a function.
fn conditions(v: &Value) -> Conds {
    let mut all = Vec::new();
    for c in [&v["condition"], &v["conditions"]] {
        match c {
            Value::Null => {}
            Value::Array(l) => all.extend(l.iter().map(Cond::of)),
            c => all.push(Cond::of(c)),
        }
    }
    all.into()
}

pub(super) enum Cond {
    All(Conds),
    Any(Conds),
    Not(Box<Cond>),
    /// A reference to a predicate file, e.g. "minecraft:tool/can_silk_touch".
    Named(Box<str>),
    SurvivesExplosion,
    KilledByPlayer,
    Block(Box<BlockTest>),
    Tool(Box<ToolTest>),
    /// `table_bonus`: the chance for each level of an enchantment on the tool.
    Bonus(Box<str>, Box<[f32]>),
    Chance(Float),
    /// `random_chance_with_enchanted_bonus`: the enchantment, the chance with it and without.
    EnchantedChance(Box<(Box<str>, Option<PerLevel>, Float)>),
    Ints(Box<(Int, Test<Int>)>),
    Floats(Box<(Float, Test<Float>)>),
    /// What only the world can tell (scores, weather, time and the like), if it could be read.
    World(Option<Box<Asked>>),
    /// The same where there is one. Whoever rolls without has looked up all that vanilla's
    /// tables ask.
    Known(Option<Box<Asked>>, Box<Known>),
}

/// A number against another, or against limits.
pub(super) enum Test<T> {
    Is(T),
    Within(Option<T>, Option<T>),
}

impl<T> Test<T> {
    fn of(v: &Value, number: fn(&Value) -> T) -> Test<T> {
        // (A provider written out has a `type`, the bounds have not.)
        if v.is_object() && v["type"].is_null() { Test::Within(v.get("min").map(number), v.get("max").map(number)) } else { Test::Is(number(v)) }
    }
}

/// What a roll knows by itself of the place, the entities and the damage.
pub(super) enum Known {
    /// Only a biome test is known here (fishing's bamboo in jungles); other parts fail.
    Biome(Option<Box<[String]>>),
    Entity(Who, Value),
    Damage(Option<DamageTest>),
}

pub(super) enum Who {
    This,
    Attacker,
    Direct,
    Nobody,
}

/// `DamageSourcePredicate`; without a damage source it fails.
#[derive(Default)]
pub(super) struct DamageTest {
    source: Option<Value>,
    direct: Option<Value>,
    /// Kinds of damage, and whether it has to be one of them.
    tags: Vec<(Vec<String>, bool)>,
    /// It asks for something that is not known.
    never: bool,
}

impl DamageTest {
    /// None: any will do.
    fn of(p: &Value) -> Option<DamageTest> {
        let mut test = DamageTest::default();
        for (k, v) in p.as_object()? {
            match strip(k) {
                "source_entity" => test.source = Some(v.clone()),
                "direct_entity" => test.direct = Some(v.clone()),
                "tags" => test.tags.extend(arr(v).iter().map(|t| {
                    let kinds = registry_set("damage_type", &format!("#{}", t["id"].as_str().unwrap_or("").trim_start_matches('#')));
                    (kinds, t["expected"].as_bool().unwrap_or(true))
                })),
                _ => test.never = true,
            }
        }
        Some(test)
    }

    fn passes(&self, kind: crate::game::DamageKind, ctx: &Ctx) -> bool {
        let one = |who: Option<&This>, p: &Option<Value>| p.as_ref().is_none_or(|p| who.is_some_and(|t| this_matches(t, p)));
        !self.never && one(ctx.attacker, &self.source) && one(ctx.direct, &self.direct) && self.tags.iter().all(|(kinds, want)| kinds.iter().any(|n| n == kind.name()) == *want)
    }
}

fn asked(c: &Option<Box<Asked>>, ctx: &Ctx) -> bool {
    c.as_ref().is_some_and(|c| ctx.world.is_some_and(|w| w.holds(c)))
}

impl Cond {
    pub(super) fn of(c: &Value) -> Cond {
        match c {
            Value::String(name) => return Cond::Named(name.as_str().into()),
            Value::Array(l) => return Cond::All(l.iter().map(Cond::of).collect()),
            _ => {}
        }
        let ask = || predicate::condition(&json_tag(c)).ok().map(Box::new);
        match strip(c["type"].as_str().or(c["condition"].as_str()).unwrap_or("")) {
            "survives_explosion" => Cond::SurvivesExplosion,
            "killed_by_player" => Cond::KilledByPlayer,
            "match_block" | "block_state_property" => {
                let more = ["nbt", "components", "predicates"].iter().any(|k| c.get(k).is_some());
                let test = Cond::Block(Box::new(BlockTest::of(c)));
                if more { Cond::All(Box::new([test, Cond::World(ask())])) } else { test }
            }
            "match_tool" => Cond::Tool(Box::new(ToolTest::of(&c["predicate"]))),
            "any_of" | "alternative" => Cond::Any(each("predicate", &c["terms"], Cond::of)),
            "all_of" => Cond::All(each("predicate", &c["terms"], Cond::of)),
            "inverted" => Cond::Not(Box::new(Cond::of(&c["term"]))),
            "table_bonus" => Cond::Bonus(c["enchantment"].as_str().unwrap_or("").into(), arr(&c["chances"]).iter().map(|v| v.as_f64().unwrap_or(0.0) as f32).collect()),
            "random_chance" => Cond::Chance(Float::of(&c["chance"])),
            "random_chance_with_enchanted_bonus" => Cond::EnchantedChance(Box::new((of_attacker(&c["enchantment"]), PerLevel::parse(&c["enchanted_chance"]).ok(), Float::of(&c["unenchanted_chance"])))),
            "location_check" => {
                let p = &c["predicate"];
                let only = p.as_object().is_some_and(|o| o.keys().all(|k| k == "biomes"));
                let biomes = match &p["biomes"] {
                    Value::String(s) => Some(registry_set("worldgen/biome", s)),
                    Value::Array(l) => Some(l.iter().filter_map(|v| v.as_str()).map(|s| strip(s).to_string()).collect()),
                    _ => None,
                };
                Cond::Known(ask(), Box::new(Known::Biome(biomes.filter(|_| only).map(Into::into))))
            }
            "entity_properties" => {
                let who = match strip(c["entity"].as_str().unwrap_or("")) {
                    "this" => Who::This,
                    "attacker" => Who::Attacker,
                    "direct_attacker" => Who::Direct,
                    _ => Who::Nobody,
                };
                Cond::Known(ask(), Box::new(Known::Entity(who, c["predicate"].clone())))
            }
            "damage_source_properties" => Cond::Known(ask(), Box::new(Known::Damage(DamageTest::of(&c["predicate"])))),
            "int_value_check" => Cond::Ints(Box::new((Int::of(&c["value"]), Test::of(&c["test"], Int::of)))),
            "float_value_check" => Cond::Floats(Box::new((Float::of(&c["value"]), Test::of(&c["test"], Float::of)))),
            _ => Cond::World(ask()),
        }
    }

    pub(super) fn holds(&self, ctx: &Ctx) -> bool {
        match self {
            Cond::All(l) => hold(l, ctx),
            Cond::Any(l) => l.iter().any(|c| c.holds(ctx)),
            Cond::Not(c) => !c.holds(ctx),
            Cond::Named(name) => {
                let mut holds = false;
                PREDICATES.with(name, ctx, &mut |p| holds = p.holds(ctx));
                holds
            }
            Cond::SurvivesExplosion => ctx.explosion_radius.is_none_or(|r| ctx.random.f32() <= 1.0 / r.max(1.0)),
            Cond::KilledByPlayer => ctx.killed_by_player,
            Cond::Block(b) => ctx.block_state.is_some_and(|s| b.passes(s)),
            Cond::Tool(t) => ctx.tool.is_some_and(|s| t.passes(s)),
            Cond::Bonus(enchantment, chances) => {
                let lvl = level_on(ctx.tool, enchantment) as usize;
                let p = chances.get(lvl.min(chances.len().saturating_sub(1))).copied().unwrap_or(0.0);
                ctx.random.f32() < p
            }
            Cond::Chance(p) => {
                // The chance is worked out before the draw.
                let p = p.get(ctx);
                ctx.random.f32() < p
            }
            Cond::EnchantedChance(c) => {
                let (enchantment, with, without) = &**c;
                let lvl = attackers_level(enchantment, ctx);
                let p = if lvl > 0 { with.as_ref().map_or(0.0, |p| p.at(lvl)) } else { without.get(ctx) };
                ctx.random.f32() < p
            }
            Cond::Ints(c) => {
                let v = c.0.get(ctx) as i64;
                let limit = |p: &Option<Int>| p.as_ref().map(|p| p.get(ctx) as i64);
                match &c.1 {
                    Test::Within(min, max) => limit(min).is_none_or(|lo| v >= lo) && limit(max).is_none_or(|hi| v <= hi),
                    Test::Is(p) => p.get(ctx) as i64 == v,
                }
            }
            Cond::Floats(c) => {
                let v = c.0.get(ctx);
                let limit = |p: &Option<Float>| p.as_ref().map(|p| p.get(ctx));
                match &c.1 {
                    Test::Within(min, max) => limit(min).is_none_or(|lo| v >= lo) && limit(max).is_none_or(|hi| v <= hi),
                    Test::Is(p) => p.get(ctx) == v,
                }
            }
            Cond::World(c) => asked(c, ctx),
            Cond::Known(c, _) if ctx.world.is_some() => asked(c, ctx),
            Cond::Known(_, known) => match &**known {
                Known::Biome(biomes) => biomes.as_ref().is_some_and(|l| ctx.biome.map(strip).is_some_and(|b| l.iter().any(|n| n == b))),
                Known::Entity(who, p) => {
                    let who = match who {
                        Who::This => ctx.this,
                        Who::Attacker => ctx.attacker,
                        Who::Direct => ctx.direct,
                        Who::Nobody => None,
                    };
                    who.is_some_and(|t| this_matches(t, p))
                }
                Known::Damage(test) => ctx.damage.is_some_and(|kind| test.as_ref().is_none_or(|t| t.passes(kind, ctx))),
            },
        }
    }
}

/// Which states of which blocks (`match_block`).
pub(super) enum BlockTest {
    /// The states that pass, from one to another each.
    States(Box<[(u16, u16)]>),
    /// Any block, or those of tags, and what its properties have to be.
    Blocks { names: Option<Box<[String]>>, state: Value, properties: Value },
}

impl BlockTest {
    fn of(c: &Value) -> BlockTest {
        let names: Option<Vec<String>> = match &c["blocks"] {
            Value::Null => c["block"].as_str().map(|b| vec![b.to_string()]),
            Value::String(s) => Some(vec![s.clone()]),
            Value::Array(l) => Some(l.iter().filter_map(|b| b.as_str()).map(str::to_string).collect()),
            _ => Some(Vec::new()),
        };
        let (state, properties) = (c["state"].clone(), c["properties"].clone());
        match names {
            Some(names) if !names.iter().any(|n| n.starts_with('#')) => {
                let mut passing: Vec<(u16, u16)> = Vec::new();
                let reg = blocks::registry();
                let mut of: Vec<_> = names.iter().filter_map(|n| reg.block(n)).collect();
                of.sort_by_key(|b| b.base);
                of.dedup_by_key(|b| b.base);
                for s in of.into_iter().flat_map(|b| b.base..b.base + b.state_count()).filter(|&s| state_matches(s, &state) && state_matches(s, &properties)) {
                    match passing.last_mut() {
                        Some(l) if l.1 + 1 == s => l.1 = s,
                        _ => passing.push((s, s)),
                    }
                }
                BlockTest::States(passing.into())
            }
            names => BlockTest::Blocks { names: names.map(Into::into), state, properties },
        }
    }

    fn passes(&self, state: u16) -> bool {
        match self {
            BlockTest::States(l) => l.iter().any(|&(from, to)| from <= state && state <= to),
            BlockTest::Blocks { names, state: s, properties } => {
                let block = blocks::registry().block_index(state);
                names.as_ref().is_none_or(|l| l.iter().any(|n| block_is(block, n))) && state_matches(state, s) && state_matches(state, properties)
            }
        }
    }
}

/// What a tool has to be (`match_tool`).
pub(super) enum ToolTest {
    Any,
    /// Vanilla's tables ask only for the item and its enchantments.
    Plain { items: Option<ItemNames>, count: Value, enchantments: Box<[EnchantmentTest]>, whole: Option<Box<ItemPred>> },
    Whole(Option<Box<ItemPred>>),
}

/// Items by their names and tags.
pub(super) struct ItemNames {
    names: Box<[String]>,
    ids: Box<[u16]>,
    tags: Box<[&'static Bits]>,
}

/// `EnchantmentsPredicate`: an enchantment in that component, one of these (or any), at one of
/// these levels.
pub(super) struct EnchantmentTest {
    component: &'static str,
    of: Option<Box<[u16]>>,
    levels: Value,
}

impl ItemNames {
    fn of(v: &Value) -> Option<ItemNames> {
        let names: Vec<String> = match v {
            Value::Null => return None,
            Value::String(s) => vec![s.clone()],
            v => arr(v).iter().filter_map(|v| v.as_str()).map(str::to_string).collect(),
        };
        let ids = names.iter().filter(|n| !n.starts_with('#')).filter_map(|n| items::item_id(strip(n))).collect();
        let tags = names.iter().filter_map(|n| items::tags().item(n.strip_prefix('#')?)).collect();
        Some(ItemNames { names: names.into(), ids, tags })
    }

    fn have(&self, s: &ItemStack) -> bool {
        if crate::plugin::content::item_id_of(s).is_some() {
            return self.names.iter().any(|n| s.is_named(n));
        }
        self.ids.contains(&s.id) || self.tags.iter().any(|t| t.contains(s.id))
    }
}

impl ToolTest {
    fn of(p: &Value) -> ToolTest {
        if p.is_null() {
            return ToolTest::Any;
        }
        let whole = predicate::item_pred(&json_tag(p)).ok().map(Box::new);
        let plain = p.as_object().is_some_and(|p| {
            p.iter().all(|(k, v)| match k.as_str() {
                "items" | "count" => true,
                "predicates" => v.as_object().is_some_and(|v| v.keys().all(|k| k == "minecraft:enchantments" || k == "minecraft:stored_enchantments")),
                _ => false,
            })
        });
        if !plain {
            return ToolTest::Whole(whole);
        }
        let mut enchantments = Vec::new();
        for component in ["enchantments", "stored_enchantments"] {
            for want in arr(&p["predicates"][format!("minecraft:{component}")]) {
                let names = |n: &str| registry_set("enchantment", n).iter().filter_map(|n| enchant::by_key(n)).map(|e| e.id).collect::<Vec<_>>();
                let of = match &want["enchantments"] {
                    Value::Null => None,
                    Value::String(s) => Some(names(s)),
                    v => Some(arr(v).iter().filter_map(|v| v.as_str()).flat_map(names).collect()),
                };
                enchantments.push(EnchantmentTest { component, of: of.map(Into::into), levels: want["levels"].clone() });
            }
        }
        ToolTest::Plain { items: ItemNames::of(&p["items"]), count: p["count"].clone(), enchantments: enchantments.into(), whole }
    }

    fn passes(&self, s: &ItemStack) -> bool {
        let as_whole = |p: &Option<Box<ItemPred>>| p.as_ref().is_some_and(|p| component_tests::item(p, s));
        match self {
            ToolTest::Any => true,
            ToolTest::Whole(p) => as_whole(p),
            ToolTest::Plain { whole, .. } if s.is_empty() => as_whole(whole),
            ToolTest::Plain { items, count, enchantments, .. } => {
                items.as_ref().is_none_or(|i| i.have(s))
                    && range_ok(s.count as f64, count)
                    && enchantments.iter().all(|t| {
                        let have = enchant::read(s, t.component);
                        have.iter().any(|(id, lvl)| t.of.as_ref().is_none_or(|l| l.contains(id)) && range_ok(*lvl as f64, &t.levels))
                    })
            }
        }
    }
}

// ---------- numbers ----------

// Vanilla's tables ask for little more than numbers between two others: those are worked out
// here. The rest goes to the evaluator of `/compute` (sim/commands/predicate.rs).

/// Whether a number provider can be worked out here: made of the plain kinds alone, which
/// cannot go wrong.
fn plain(v: &Value) -> bool {
    match v {
        Value::Number(_) | Value::Null => true,
        Value::Object(m) => match m.get("type").and_then(|t| t.as_str()).map(strip) {
            Some("constant") => true,
            Some("uniform") | None => plain(&v["min"]) && plain(&v["max"]),
            Some("binomial") => plain(&v["n"]) && plain(&v["p"]),
            Some("add") | Some("sum") => v["inputs"].is_array() && arr(&v["inputs"]).iter().all(plain),
            _ => false,
        },
        _ => false,
    }
}

/// An int provider (`ContextIntProvider`).
pub(super) enum Int {
    Is(i32),
    /// Uniform draws are of whole numbers in [min, max].
    Between(Box<(Int, Int)>),
    Sum(Box<[Int]>),
    Binomial(Box<(Int, Float)>),
    Other(Option<Box<IntP>>),
}

/// A float provider (`ContextFloatProvider`).
pub(super) enum Float {
    Is(f32),
    Between(Box<(Float, Float)>),
    /// The inputs added up (each drawn on its own).
    Sum(Box<[Float]>),
    Int(Box<Int>),
    Other(Option<Box<FloatP>>),
}

impl Int {
    pub(super) fn of(v: &Value) -> Int {
        match v {
            Value::Number(n) => return Int::Is(n.as_i64().unwrap_or_else(|| n.as_f64().unwrap_or(0.0) as i64) as i32),
            Value::Null => return Int::Is(0),
            v if !plain(v) => return Int::Other(predicate::int_provider(&json_tag(v)).ok().map(Box::new)),
            _ => {}
        }
        match v["type"].as_str().map(strip) {
            Some("constant") => Int::of(&v["value"]),
            Some("add") | Some("sum") => Int::Sum(arr(&v["inputs"]).iter().map(Int::of).collect()),
            Some("binomial") => Int::Binomial(Box::new((Int::of(&v["n"]), Float::of(&v["p"])))),
            _ => Int::Between(Box::new((Int::of(&v["min"]), Int::of(&v["max"])))),
        }
    }

    pub(super) fn get(&self, ctx: &Ctx) -> i32 {
        match self {
            Int::Is(n) => *n,
            Int::Between(b) => {
                let (lo, hi) = (b.0.get(ctx), b.1.get(ctx));
                ctx.random.between(lo, hi)
            }
            Int::Sum(l) => i32::try_from(l.iter().map(|i| i.get(ctx) as i64).sum::<i64>()).unwrap_or(0),
            Int::Binomial(b) => {
                let n = b.0.get(ctx);
                let p = b.1.get(ctx);
                (0..n).filter(|_| ctx.random.f32() < p).count() as i32
            }
            Int::Other(p) => p.as_ref().map_or(0, |p| ctx.world.map_or_else(|| crate::game::sim::loot_int(p, ctx), |w| w.int(p))),
        }
    }
}

impl Float {
    pub(super) fn of(v: &Value) -> Float {
        match v {
            Value::Number(n) => return Float::Is(n.as_f64().unwrap_or(0.0) as f32),
            Value::Null => return Float::Is(0.0),
            v if !plain(v) => return Float::Other(predicate::float_provider(&json_tag(v)).ok().map(Box::new)),
            _ => {}
        }
        match v["type"].as_str().map(strip) {
            Some("constant") => Float::of(&v["value"]),
            Some("add") | Some("sum") => Float::Sum(arr(&v["inputs"]).iter().map(Float::of).collect()),
            Some("binomial") => Float::Int(Box::new(Int::of(v))),
            _ => Float::Between(Box::new((Float::of(&v["min"]), Float::of(&v["max"])))),
        }
    }

    pub(super) fn get(&self, ctx: &Ctx) -> f32 {
        match self {
            Float::Is(n) => *n,
            Float::Between(b) => {
                let (lo, hi) = (b.0.get(ctx), b.1.get(ctx));
                if hi <= lo { lo } else { ctx.random.f32() * (hi - lo) + lo }
            }
            Float::Sum(l) => l.iter().map(|i| i.get(ctx)).sum(),
            Float::Int(i) => i.get(ctx) as f32,
            Float::Other(p) => p.as_ref().map_or(0.0, |p| ctx.world.map_or_else(|| crate::game::sim::loot_float(p, ctx), |w| w.float(p))),
        }
    }
}

// ---------- modifiers (loot functions) ----------

/// Modifiers, one after the other.
pub(super) struct Steps(Box<[Step]>);

enum Step {
    /// An `item_modifier` file.
    Named(Box<str>),
    Do(Conds, Do),
}

enum Do {
    /// `set_count`: how many, and whether they come on top.
    Count(Int, bool),
    ExplosionDecay,
    /// `apply_bonus` of an enchantment on the tool.
    Bonus(Box<str>, Formula),
    /// `limit_count` to a number, or between two.
    AtMost(Int),
    Limit(Option<Int>, Option<Int>),
    /// `enchanted_count_increase`: for each level of the attacker's enchantment, up to a limit.
    PerLevel(Box<str>, Float, i32),
    /// `sequence`
    All(Steps),
    /// `filtered`: what is done to those that pass a test, and to the others.
    Filtered(Box<(Option<Option<ItemPred>>, Steps, Steps)>),
    /// `set_contents`
    Fill(Option<Holds>, Box<[Entry]>),
    /// `modify_contents`
    Inside(Option<Holds>, Steps),
    /// One of those in `modify`.
    Other(Box<str>, Value),
}

enum Formula {
    OreDrops,
    Uniform(i32),
    Binomial { extra: i32, probability: f32 },
    None,
}

impl Steps {
    /// One function, a list of them, or an `item_modifier` id.
    pub(super) fn of(m: &Value) -> Steps {
        let mut steps = Vec::new();
        Steps::read(m, &mut steps);
        Steps(steps.into())
    }

    /// The one of a file.
    pub(super) fn named(id: &str) -> Steps {
        Steps(Box::new([Step::Named(id.into())]))
    }

    fn read(m: &Value, steps: &mut Vec<Step>) {
        match m {
            Value::Null => {}
            Value::Array(l) => l.iter().for_each(|f| Steps::read(f, steps)),
            Value::String(name) => steps.push(Step::Named(name.as_str().into())),
            f => steps.push(Step::Do(conditions(f), Do::of(f))),
        }
    }

    /// One stack through all of them. An empty stack comes out when it is dropped.
    pub(super) fn run(&self, ctx: &Ctx, mut r: Rolled) -> Rolled {
        for step in &self.0 {
            match step {
                Step::Named(name) => MODIFIERS.with(name, ctx, &mut |m| r = m.run(ctx, r.clone())),
                Step::Do(when, what) => {
                    if hold(when, ctx) {
                        r = what.apply(ctx, r);
                    }
                }
            }
        }
        r
    }
}

impl Do {
    fn of(f: &Value) -> Do {
        let ty = strip(f["type"].as_str().or(f["function"].as_str()).unwrap_or(""));
        let holds = || f["component"].as_str().and_then(Holds::named);
        match ty {
            "set_count" => Do::Count(Int::of(&f["count"]), f["add"].as_bool() == Some(true)),
            "explosion_decay" => Do::ExplosionDecay,
            "apply_bonus" => {
                let p = &f["parameters"];
                let formula = match strip(f["formula"].as_str().unwrap_or("")) {
                    "ore_drops" => Formula::OreDrops,
                    "uniform_bonus_count" => Formula::Uniform(p["bonusMultiplier"].as_f64().unwrap_or(1.0) as i32),
                    "binomial_with_bonus_count" => Formula::Binomial { extra: p["extra"].as_i64().unwrap_or(0) as i32, probability: p["probability"].as_f64().unwrap_or(0.5) as f32 },
                    _ => Formula::None,
                };
                Do::Bonus(f["enchantment"].as_str().unwrap_or("").into(), formula)
            }
            "limit_count" if f["limit"].is_number() => Do::AtMost(Int::of(&f["limit"])),
            "limit_count" => Do::Limit(f["limit"].get("min").map(Int::of), f["limit"].get("max").map(Int::of)),
            "enchanted_count_increase" | "looting_enchant" => Do::PerLevel(of_attacker(&f["enchantment"]), Float::of(&f["count"]), f["limit"].as_i64().unwrap_or(0) as i32),
            "sequence" => Do::All(Steps::of(&f["functions"])),
            "filtered" => {
                let filter = &f["item_filter"];
                let filter = (!filter.is_null()).then(|| predicate::item_pred(&json_tag(filter)).ok());
                Do::Filtered(Box::new((filter, Steps::of(&f["on_pass"]), Steps::of(&f["on_fail"]))))
            }
            "set_contents" => Do::Fill(holds(), entries(&f["entries"])),
            "modify_contents" => Do::Inside(holds(), Steps::of(&f["modifier"])),
            ty => Do::Other(ty.into(), f.clone()),
        }
    }

    fn apply(&self, ctx: &Ctx, mut r: Rolled) -> Rolled {
        let (c, was) = (r.count, r.stack.count);
        let n = match self {
            Do::Count(n, add) => n.get(ctx) + if *add { c } else { 0 },
            Do::ExplosionDecay => match ctx.explosion_radius {
                Some(r) => {
                    let p = 1.0 / r.max(1.0);
                    (0..c).filter(|_| ctx.random.f32() <= p).count() as i32
                }
                None => c,
            },
            Do::Bonus(enchantment, formula) => {
                let lvl = level_on(ctx.tool, enchantment);
                match formula {
                    Formula::OreDrops if lvl > 0 => c * (ctx.random.below(lvl as usize + 2) as i32 - 1).max(0) + c,
                    Formula::Uniform(m) => c + ctx.random.below((m * lvl).max(0) as usize + 1) as i32,
                    Formula::Binomial { extra, probability } => c + (0..(lvl + extra).max(0)).filter(|_| ctx.random.f32() < *probability).count() as i32,
                    Formula::OreDrops | Formula::None => c,
                }
            }
            Do::AtMost(n) => c.min(n.get(ctx)),
            Do::Limit(lo, hi) => {
                let limit = |p: &Option<Int>| p.as_ref().map(|p| p.get(ctx));
                let (lo, hi) = (limit(lo), limit(hi));
                // (Between two that are the wrong way round, the lower limit counts.)
                hi.map_or(c, |hi| c.min(hi)).max(lo.unwrap_or(i32::MIN))
            }
            Do::PerLevel(enchantment, count, limit) => match attackers_level(enchantment, ctx) {
                0 => c,
                level => {
                    let n = c + (count.get(ctx) * level as f32 + 0.5).floor() as i32;
                    if *limit > 0 { n.min(*limit) } else { n }
                }
            },
            Do::All(steps) => return steps.run(ctx, r),
            Do::Filtered(f) => {
                let (filter, pass, fail) = &**f;
                let passes = filter.as_ref().is_none_or(|p| p.as_ref().is_some_and(|p| component_tests::item(p, &r.stack)));
                return if passes { pass } else { fail }.run(ctx, r);
            }
            Do::Fill(holds, entries) => {
                if let Some(holds) = holds.filter(|_| !r.stack.is_empty()) {
                    let mut inside = Vec::new();
                    for e in entries {
                        e.expand(ctx, &mut |c| c.give(ctx, &mut |r| split_stack(r, true, &mut inside)));
                    }
                    holds.fill(&mut r.stack, inside);
                }
                return r.since(was);
            }
            Do::Inside(holds, steps) => {
                if let Some((holds, mut inside)) = holds.and_then(|h| Some((h, h.items(&r.stack)?))) {
                    for i in inside.iter_mut().filter(|i| !i.is_empty()) {
                        let r = steps.run(ctx, Rolled::new(i.clone()));
                        *i = r.stack.with_count(r.count.min(r.stack.max_stack() as i32) as u8);
                    }
                    holds.fill(&mut r.stack, inside);
                }
                return r.since(was);
            }
            Do::Other(ty, f) => return if modify(ty, f, ctx, &mut r.stack) { r.since(was) } else { Rolled::new(ItemStack::EMPTY) },
        };
        r.set(n);
        r
    }
}
