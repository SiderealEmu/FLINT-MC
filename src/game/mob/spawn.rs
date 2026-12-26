//! Spawning rules: vanilla `MobSpawnSettings` (biome spawn lists), `SpawnPlacements`, the
//! per-type spawn rules and the checks `NaturalSpawner` makes on a new mob. The sim
//! (`sim/spawner.rs`) chooses chunks, counts mobs against the caps and adds what spawns.

use super::blocks::{SpawnClass, pathfindable_land, valid_spawn};
use super::scene::Ent;
use super::types::{Category, MobType, Placement};
use super::own::{Change, OwnMob};
use super::types_gen::base;
use super::view::{BlockView, HM_WORLD_SURFACE};
use super::{Cx, Difficulty, Mob, SpawnReason, attr, fluid};
use crate::data::reloaded::{BlockTag, Reloaded};
use crate::game::envattr::{self, Attr, Now, Val};
use crate::data::behavior;
use crate::data::blocks::{flag, registry};
use crate::data::items::{Bits, tags};
use crate::game::physics::Aabb;
use crate::nbt::Tag;
use crate::plugin::mobs::Spawn;
use crate::world::dim::Dim;
use crate::world::worldgen::feature::predicate::parse_biomes;
use crate::world::worldgen::providers::IntP;
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::structure;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// The random numbers spawning draws: the level's random, or world generation's seeded one.
pub trait Rand {
    /// 0..n (n > 0).
    fn int(&mut self, n: i32) -> i32;
    fn float(&mut self) -> f32;
    fn bool(&mut self) -> bool;
    /// A number a world generation provider makes.
    fn provided(&mut self, by: &IntP) -> i32 {
        by.sample(&mut crate::world::worldgen::rand::Random::legacy((self.int(i32::MAX) as i64) << 20 ^ self.int(i32::MAX) as i64))
    }
}

impl Rand for super::Rng {
    fn int(&mut self, n: i32) -> i32 {
        super::Rng::int(self, n)
    }
    fn float(&mut self) -> f32 {
        super::Rng::float(self)
    }
    fn bool(&mut self) -> bool {
        super::Rng::bool(self)
    }
    fn provided(&mut self, by: &IntP) -> i32 {
        match &mut self.land {
            Some(r) => by.sample(r),
            None => by.sample(&mut Random::xoroshiro(self.u64() as i64)),
        }
    }
}

impl Rand for crate::world::worldgen::rand::Random {
    fn int(&mut self, n: i32) -> i32 {
        self.next_int_bound(n)
    }
    fn float(&mut self) -> f32 {
        self.next_float()
    }
    fn bool(&mut self) -> bool {
        self.next_bool()
    }
}

// ---------------------------------------------------------------- spawn lists

/// A spawn entry's group size (`IntProvider`: `ConstantInt`, `UniformInt` or another one that
/// data packs may use; equal only to the same kind).
#[derive(Clone, Copy, Debug)]
pub enum Count {
    Const(i32),
    Uniform(i32, i32),
    Other(&'static IntP),
}

impl PartialEq for Count {
    fn eq(&self, other: &Count) -> bool {
        match (*self, *other) {
            (Count::Const(a), Count::Const(b)) => a == b,
            (Count::Uniform(a, b), Count::Uniform(c, d)) => (a, b) == (c, d),
            (Count::Other(a), Count::Other(b)) => std::ptr::eq(a, b),
            _ => false,
        }
    }
}

impl Count {
    pub fn sample(self, r: &mut impl Rand) -> i32 {
        match self {
            Count::Const(v) => v,
            Count::Uniform(lo, hi) => r.int(hi - lo + 1) + lo,
            Count::Other(by) => r.provided(by),
        }
    }

    fn read(t: Option<&Tag>) -> Count {
        /// The packs' other providers, each made once: spawn lists are read again now and then.
        static OTHERS: OnceLock<std::sync::Mutex<HashMap<String, &'static IntP>>> = OnceLock::new();
        let Some(c) = t.and_then(Tag::as_compound) else { return Count::Const(t.and_then(Tag::as_i64).unwrap_or(1) as i32) };
        let get = |k: &str| c.int(k).unwrap_or(0) as i32;
        match c.str("type").map(|s| s.strip_prefix("minecraft:").unwrap_or(s)) {
            Some("constant") => Count::Const(get("value")),
            Some("uniform") => Count::Uniform(get("min_inclusive"), get("max_inclusive")),
            _ => {
                let json = crate::game::predicate::tag_json(&Tag::Compound(c.clone()));
                let mut others = OTHERS.get_or_init(Default::default).lock().unwrap();
                let made = others.entry(json.to_string()).or_insert_with(|| Box::leak(Box::new(IntP::parse(&json).unwrap_or(IntP::Const(1)))));
                Count::Other(made)
            }
        }
    }
}

/// `MobSpawnSettings.SpawnerData` with its weight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    pub ty: u16,
    /// The mob of a plugin's own that comes, made like `ty`.
    pub own: Option<&'static OwnMob>,
    pub count: Count,
    pub weight: i32,
}

/// A weighted spawn list (`WeightedList<SpawnerData>`).
#[derive(Clone, Debug, Default)]
pub struct List {
    pub entries: Vec<Entry>,
    pub total: i32,
}

impl List {
    pub const EMPTY: List = List { entries: Vec::new(), total: 0 };

    pub fn is_empty(&self) -> bool {
        self.total <= 0
    }
    /// `WeightedList.getRandom`.
    pub fn random(&self, r: &mut impl Rand) -> Option<Entry> {
        if self.total <= 0 {
            return None;
        }
        let mut i = r.int(self.total);
        for e in &self.entries {
            i -= e.weight;
            if i < 0 {
                return Some(*e);
            }
        }
        None
    }
    /// `WeightedList.contains`: the same type and group size (weights are not compared).
    pub fn contains(&self, e: &Entry) -> bool {
        self.entries.iter().any(|x| x.ty == e.ty && x.count == e.count && x.own.map(|o| &o.id) == e.own.map(|o| &o.id))
    }

    /// A list as `env_format` stores it.
    fn read(t: &Tag) -> List {
        let mut l = List::default();
        for e in t.as_list().unwrap_or_default().iter().filter_map(Tag::as_compound) {
            let name = e.str("type").unwrap_or("");
            // (An entity that is no mob, such as an arrow, counts as one of the misc ones.)
            let ty = super::types::by_name(name.strip_prefix("minecraft:").unwrap_or(name)).filter(|ty| super::types::get(*ty).category != Category::Misc);
            // Vanilla turns misc entries into pigs.
            let ty = ty.unwrap_or(super::types_gen::id::PIG);
            let weight = e.int("weight").unwrap_or(1) as i32;
            l.total += weight;
            l.entries.push(Entry { ty, own: None, count: Count::read(e.get("count")), weight });
        }
        l
    }
}

/// `MobSpawnCost`: how much a mob charges the spawn potential around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cost {
    pub budget: f64,
    pub charge: f64,
}

/// What turns up by itself in a place (`MobSpawnSettings`, the value of the attribute
/// `natural_mob_spawns`).
#[derive(Clone, Debug, Default)]
pub struct Settings {
    lists: [Option<List>; 8],
    costs: Vec<(u16, Cost)>,
}

impl Settings {
    /// `getMobsToSpawn`.
    pub fn mobs(&self, c: Category) -> &List {
        static EMPTY: List = List::EMPTY;
        self.lists[c.index()].as_ref().unwrap_or(&EMPTY)
    }
    /// The types that cost something here.
    pub fn costly(&self) -> impl Iterator<Item = u16> + '_ {
        self.costs.iter().map(|c| c.0)
    }
    pub fn cost(&self, ty: u16) -> Option<Cost> {
        self.costs.iter().find(|(t, _)| *t == ty).map(|(_, c)| *c)
    }

    /// Settings as `env_format` stores them.
    pub fn read(t: &Tag) -> Settings {
        let mut s = Settings::default();
        let Some(t) = t.as_compound() else { return s };
        for (name, list) in t.compound("spawns_by_category").into_iter().flat_map(|c| &c.0) {
            if let Some(c) = CATEGORIES.iter().find(|c| c.name() == name) {
                s.lists[c.index()] = Some(List::read(list));
            }
        }
        for (name, c) in t.compound("spawn_costs").into_iter().flat_map(|c| &c.0) {
            let (Some(ty), Some(c)) = (super::types::by_name(name.strip_prefix("minecraft:").unwrap_or(name)), c.as_compound()) else { continue };
            s.costs.push((ty, Cost { budget: c.float("energy_budget").unwrap_or(0.0), charge: c.float("charge").unwrap_or(0.0) }));
        }
        s
    }

    fn is_empty(&self) -> bool {
        self.costs.is_empty() && self.lists.iter().all(Option::is_none)
    }

    /// `MobSpawnSettingsModifier.Overlay`: what `over` says of a category or of a mob's cost
    /// stands in for what `under` does.
    pub fn overlay(under: &Arc<Settings>, over: &Arc<Settings>) -> Arc<Settings> {
        if under.is_empty() {
            return over.clone();
        }
        if over.is_empty() {
            return under.clone();
        }
        let mut s = Settings::clone(under);
        for (list, by) in s.lists.iter_mut().zip(&over.lists) {
            if by.is_some() {
                list.clone_from(by);
            }
        }
        for (ty, cost) in &over.costs {
            match s.costs.iter_mut().find(|(t, _)| t == ty) {
                Some(c) => c.1 = *cost,
                None => s.costs.push((*ty, *cost)),
            }
        }
        Arc::new(s)
    }
}

const CATEGORIES: [Category; 8] = [
    Category::Monster,
    Category::Creature,
    Category::Ambient,
    Category::Axolotls,
    Category::UndergroundWaterCreature,
    Category::WaterCreature,
    Category::WaterAmbient,
    Category::Misc,
];

/// What turns up in each biome of a dimension, by Flint's biome ids.
pub type Biomes = Arc<[Arc<Settings>]>;

/// What plugins say of what turns up in a biome.
#[derive(Clone, Debug, Default)]
pub struct Told {
    /// Mobs of their own, and those of the game's whose place there they changed.
    more: Settings,
    /// The game's mobs that are there only as `more` has them.
    instead: Vec<u16>,
}

impl Told {
    fn add(&mut self, e: Entry) {
        let list = self.more.lists[super::types::get(e.ty).category.index()].get_or_insert_default();
        list.total += e.weight;
        list.entries.push(e);
    }
}

impl List {
    /// Take out the game's own mobs that `of` names.
    fn without(&mut self, of: impl Fn(u16) -> bool) {
        self.entries.retain(|e| e.own.is_some() || !of(e.ty));
        self.total = self.entries.iter().map(|e| e.weight).sum();
    }
}

/// The biomes that a plugin names for a mob, each once.
fn told_biomes(mob: &str, names: &[String]) -> Vec<u8> {
    let mut biomes = Vec::new();
    for name in names {
        if name == "*" {
            biomes.extend(0..registry().biomes.len());
            continue;
        }
        match parse_biomes(&serde_json::json!([name])) {
            Ok(some) => biomes.extend(some.into_iter().map(usize::from)),
            Err(why) => log::error!("the mob {mob} does not turn up there: {why}"),
        }
    }
    biomes.sort_unstable();
    biomes.dedup();
    biomes.into_iter().map(|b| b as u8).collect()
}

/// What plugins say of each biome, of their own mobs and of the game's; None when they say nothing.
pub fn own_spawns(mobs: &'static [OwnMob], changes: &[&Change]) -> Option<Vec<Told>> {
    if mobs.iter().all(|m| m.spawns.is_empty()) && changes.iter().all(|c| c.spawns.is_empty()) {
        return None;
    }
    let mut all: Vec<Told> = vec![Told::default(); registry().biomes.len()];
    let entry = |ty, own, s: &Spawn| {
        let count = if s.min == s.max { Count::Const(s.min) } else { Count::Uniform(s.min, s.max) };
        Entry { ty, own, count, weight: s.weight }
    };
    for (own, s) in mobs.iter().flat_map(|m| m.spawns.iter().map(move |s| (m, s))) {
        for b in told_biomes(&own.id, &s.biomes) {
            all[b as usize].add(entry(own.ty, Some(own), s));
        }
    }
    for (c, s) in changes.iter().flat_map(|c| c.spawns.iter().map(move |s| (c, s))) {
        for b in told_biomes(super::own::type_id(c.ty), &s.biomes) {
            let told = &mut all[b as usize];
            // What was said of it here before counts no longer.
            if told.instead.contains(&c.ty) {
                told.more.lists.iter_mut().flatten().for_each(|l| l.without(|ty| ty == c.ty));
            } else {
                told.instead.push(c.ty);
            }
            if s.weight > 0 {
                told.add(entry(c.ty, None, s));
            }
        }
    }
    Some(all)
}

/// Where the game's own mobs turn up as Mojang has it, whatever packs say: mob, biome, weight, and how many at once.
pub fn games_own() -> Vec<(String, String, u32, u32, u32)> {
    let pack = crate::vanilla::datapack();
    let mut all = Vec::new();
    let mut files: Vec<&str> = pack.names().filter(|n| n.starts_with("worldgen/biome/")).collect();
    files.sort_unstable();
    for file in files {
        let Some(json) = pack.get(file).and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else { continue };
        let says = &json["attributes"]["minecraft:gameplay/natural_mob_spawns"];
        let here = Settings::read(&crate::game::predicate::json_tag(says.get("argument").unwrap_or(says)));
        for e in here.lists.iter().flatten().flat_map(|l| &l.entries) {
            let (min, max) = match e.count {
                Count::Const(n) => (n, n),
                Count::Uniform(min, max) => (min, max),
                Count::Other(_) => (1, 1),
            };
            let biome = file.replacen("worldgen/biome/", "minecraft:", 1);
            all.push((super::own::type_id(e.ty).to_string(), biome, e.weight.max(0) as u32, min.max(1) as u32, max.max(1) as u32));
        }
    }
    all
}

/// The same biomes with what plugins say of them.
pub fn with_own(biomes: &Biomes, own: &[Told]) -> Biomes {
    let both = |(s, own): (&Arc<Settings>, &Told)| {
        if own.instead.is_empty() && own.more.is_empty() {
            return s.clone();
        }
        let mut s = Settings::clone(s);
        if !own.instead.is_empty() {
            s.lists.iter_mut().flatten().for_each(|l| l.without(|ty| own.instead.contains(&ty)));
        }
        for (list, more) in s.lists.iter_mut().zip(&own.more.lists) {
            if let Some(more) = more {
                let list = list.get_or_insert_default();
                list.total += more.total;
                list.entries.extend(more.entries.iter().copied());
            }
        }
        Arc::new(s)
    };
    biomes.iter().zip(own).map(both).collect()
}

/// `StructureSpawnOverride`: what comes in a structure instead of the biome's mobs.
pub struct InStructure {
    /// In its pieces, not anywhere in the box around it.
    pub pieces: bool,
    pub mobs: List,
}

/// What a structure (by its place in the registry) says about mobs of a category.
pub fn in_structure(def: usize, c: Category) -> Option<&'static InStructure> {
    static ALL: OnceLock<Vec<[Option<InStructure>; 8]>> = OnceLock::new();
    let read = |d: &structure::Def| {
        CATEGORIES.map(|c| {
            let o = d.json.get("spawn_overrides")?.get(c.name())?;
            let mobs = List::read(&crate::game::predicate::json_tag(&o["spawns"]));
            Some(InStructure { pieces: o["bounding_box"] == "piece", mobs })
        })
    };
    ALL.get_or_init(|| structure::registry().defs.iter().map(read).collect())[def][c.index()].as_ref()
}

/// `NetherFortressStructure.FORTRESS_ENEMIES`: what comes on nether bricks anywhere in the box
/// around a fortress, whatever data packs say about its pieces.
pub fn fortress_enemies() -> &'static List {
    static L: OnceLock<List> = OnceLock::new();
    L.get_or_init(|| {
        use super::types_gen::id;
        let entries = [
            (id::BLAZE, Count::Uniform(2, 3), 10),
            (id::ZOMBIFIED_PIGLIN, Count::Const(4), 5),
            (id::WITHER_SKELETON, Count::Const(5), 8),
            (id::SKELETON, Count::Const(5), 2),
            (id::MAGMA_CUBE, Count::Const(4), 3),
        ];
        let entries: Vec<Entry> = entries.into_iter().map(|(ty, count, weight)| Entry { ty, own: None, count, weight }).collect();
        List { total: entries.iter().map(|e| e.weight).sum(), entries }
    })
}

/// What turns up by itself in each biome of a dimension: right now, or (without a moment)
/// while the world is made.
pub fn biome_settings(d: Dim, now: Option<&Now>) -> Biomes {
    let own = crate::plugin::content::get();
    match now.filter(|_| envattr::by_clock(d, Attr::NATURAL_MOB_SPAWNS)) {
        // Hardly ever: a data pack's timeline has a say in it.
        Some(now) => {
            let here = in_biomes(|b| now.at(Attr::NATURAL_MOB_SPAWNS, || b));
            match own.and_then(|c| c.own_spawns()) {
                Some(own) => with_own(&here, own),
                None => here,
            }
        }
        None => own.and_then(|c| c.mob_settings(d)).unwrap_or_else(|| plain_settings(d)).clone(),
    }
}

/// What dimension and biomes say in the data packs' files.
pub fn plain_settings(d: Dim) -> &'static Biomes {
    static ALL: crate::world::dimtype::PerType<Biomes> = crate::world::dimtype::PerType::new();
    ALL.get(d, |d| in_biomes(|b| envattr::in_worldgen(d, Attr::NATURAL_MOB_SPAWNS, b)))
}

fn in_biomes(value: impl Fn(u8) -> Val) -> Biomes {
    let settings = |b: usize| match value(b as u8) {
        Val::Spawns(s) => s,
        _ => Arc::default(),
    };
    (0..registry().biomes.len()).map(settings).collect()
}

pub(crate) fn biome_in(biome: u8, tag: &str) -> bool {
    static T: Reloaded<std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>> = Reloaded::new();
    let mut m = T.get_or_init(Default::default).lock().unwrap();
    m.entry(tag.to_string())
        .or_insert_with(|| {
            let mut out = Vec::new();
            crate::world::worldgen::feature::predicate::biome_tag(tag, &mut out);
            out
        })
        .contains(&biome)
}

// ---------------------------------------------------------------- blocks

struct BlockTags {
    animals: &'static Bits,
    prevent_inside: &'static Bits,
    fire: &'static Bits,
    sand: &'static Bits,
    leaves: &'static Bits,
}

fn block_tags() -> &'static BlockTags {
    static T: Reloaded<BlockTags> = Reloaded::new();
    T.get_or_init(|| BlockTags {
        animals: tag("animals_spawnable_on"),
        prevent_inside: tag("prevent_mob_spawning_inside"),
        fire: tag("fire"),
        sand: tag("sand"),
        leaves: tag("leaves"),
    })
}

fn tag(name: &str) -> &'static Bits {
    static EMPTY: Bits = Bits::empty();
    tags().block(name).unwrap_or(&EMPTY)
}

#[inline]
fn is(bits: &Bits, state: u16) -> bool {
    bits.contains(registry().block_index(state))
}

#[inline]
fn name(state: u16) -> &'static str {
    registry().block_of(state).name
}

fn spawn_class(t: &MobType) -> SpawnClass {
    match t.name {
        "polar_bear" => SpawnClass::PolarBear,
        "ocelot" => SpawnClass::Ocelot,
        "parrot" => SpawnClass::Parrot,
        _ if t.has(MobType::FIRE_IMMUNE) => SpawnClass::FireImmune,
        _ => SpawnClass::Normal,
    }
}

/// `EntityType.isBlockDangerous`.
pub fn dangerous(t: &MobType, state: u16) -> bool {
    static DEFAULT: BlockTag = BlockTag::new("default_immune_to");
    let immune = match t.name {
        "fox" => tag("fox_immune_to"),
        "polar_bear" => tag("polar_bear_immune_to"),
        "snow_golem" => tag("snow_golem_immune_to"),
        "stray" => tag("stray_immune_to"),
        "wither" => tag("wither_immune_to"),
        "wither_skeleton" => tag("wither_skeleton_immune_to"),
        _ => DEFAULT.bits(),
    };
    if is(immune, state) {
        return false;
    }
    let n = name(state);
    if !t.has(MobType::FIRE_IMMUNE) && burning(state) {
        return true;
    }
    matches!(n, "wither_rose" | "sweet_berry_bush" | "cactus" | "powder_snow")
}

/// `NodeEvaluator.isBurningBlock`.
fn burning(state: u16) -> bool {
    if is(block_tags().fire, state) {
        return true;
    }
    match name(state) {
        "lava" | "magma_block" | "lava_cauldron" => true,
        "campfire" | "soul_campfire" => registry().prop(state, "lit") == Some("true"),
        _ => false,
    }
}

/// `NaturalSpawner.isValidEmptySpawnBlock` (with the block's own fluid unless `no_fluid`).
pub fn valid_empty(t: &MobType, state: u16, no_fluid: bool) -> bool {
    !behavior::full_block_shape(state)
        && !behavior::signal_source(state)
        && (no_fluid || fluid::of(state).is_empty())
        && !is(block_tags().prevent_inside, state)
        && !dangerous(t, state)
}

/// `SpawnUtil.Strategy.LEGACY_IRON_GOLEM`: a block villagers can call an iron golem onto
/// (`state`), with air or a liquid on top of it (`above`): solid or powder snow, but not
/// glass, leaves, ice, cobwebs, cactus and a few more.
pub fn golem_can_spawn_on(state: u16, above: u16) -> bool {
    // (A plugin block that light goes through is a kind of glass.)
    let n = name(registry().form_of(state).unwrap_or(state));
    let banned = matches!(
        n,
        "cobweb" | "cactus" | "glass_pane" | "conduit" | "ice" | "tnt" | "glowstone" | "beacon" | "sea_lantern" | "frosted_ice" | "tinted_glass" | "glass"
    ) || n.ends_with("_stained_glass_pane")
        || n.ends_with("_stained_glass")
        || is(block_tags().leaves, state);
    if banned {
        return false;
    }
    let (r, a) = (registry().info(state), registry().info(above));
    (a.has(flag::AIR) || a.has(flag::LIQUID)) && (r.has(flag::SOLID) || n == "powder_snow")
}

/// `SpawnPlacements.isSpawnPositionOk` (inside the world border).
pub fn placement_ok(t: &MobType, v: &dyn BlockView, p: [i32; 3]) -> bool {
    let [x, y, z] = p;
    if t.placement == Placement::None {
        return true;
    }
    if !v.border().contains_block(p) {
        return false;
    }
    match t.placement {
        Placement::None => true,
        Placement::InWater => fluid::of(v.block(x, y, z)).is_water() && !registry().info(v.block(x, y + 1, z)).has(flag::CONDUCTOR),
        Placement::InLava => fluid::of(v.block(x, y, z)).is_lava(),
        Placement::OnGround => {
            valid_spawn(v.block(x, y - 1, z), spawn_class(t)) && valid_empty(t, v.block(x, y, z), false) && valid_empty(t, v.block(x, y + 1, z), false)
        }
    }
}

/// `SpawnPlacementType.adjustSpawnPosition`: ground mobs step down onto a block they can
/// walk through (snow layers, carpets).
pub fn adjust_position(t: &MobType, v: &dyn BlockView, p: [i32; 3]) -> [i32; 3] {
    if t.placement == Placement::OnGround && pathfindable_land(v.block(p[0], p[1] - 1, p[2])) { [p[0], p[1] - 1, p[2]] } else { p }
}

// ---------------------------------------------------------------- spawn rules

/// What spawn rules read besides the mob context: the world's seed and sea level.
#[derive(Clone, Copy, Debug)]
pub struct Level {
    pub seed: i64,
    pub sea_level: i32,
    /// Generating a chunk: the slime chunk check works (`WorldGenLevel`).
    pub worldgen: bool,
}

fn is_spawner(r: SpawnReason) -> bool {
    matches!(r, SpawnReason::Spawner | SpawnReason::TrialSpawner)
}

fn ignores_light(r: SpawnReason) -> bool {
    r == SpawnReason::TrialSpawner
}

fn sky(cx: &Cx, p: [i32; 3]) -> i32 {
    cx.view.light(p[0], p[1], p[2]).0 as i32
}

fn block_light(cx: &Cx, p: [i32; 3]) -> i32 {
    cx.view.light(p[0], p[1], p[2]).1 as i32
}

/// `getRawBrightness(pos, darkening)`.
fn raw(cx: &Cx, p: [i32; 3], darkening: i32) -> i32 {
    let (s, b) = cx.view.light(p[0], p[1], p[2]);
    (s as i32 - darkening).max(b as i32)
}

fn can_see_sky(cx: &Cx, p: [i32; 3]) -> bool {
    sky(cx, p) >= 15
}

fn below(cx: &Cx, p: [i32; 3]) -> u16 {
    cx.view.block(p[0], p[1] - 1, p[2])
}

fn bright_enough(cx: &Cx, p: [i32; 3]) -> bool {
    raw(cx, p, 0) > 8
}

/// `Mob.checkMobSpawnRules`.
fn mob_rule(t: &MobType, cx: &Cx, r: SpawnReason, p: [i32; 3]) -> bool {
    is_spawner(r) || valid_spawn(below(cx, p), spawn_class(t))
}

/// `Animal.checkAnimalSpawnRules`.
fn animal_rule(cx: &Cx, r: SpawnReason, p: [i32; 3]) -> bool {
    is(block_tags().animals, below(cx, p)) && (ignores_light(r) || bright_enough(cx, p))
}

/// `Monster.isDarkEnoughToSpawn`.
pub fn dark_enough(cx: &Cx, p: [i32; 3], rnd: &mut impl Rand) -> bool {
    if sky(cx, p) > rnd.int(32) {
        return false;
    }
    let limit = cx.dim.monster_block_light_limit;
    if limit < 15 && block_light(cx, p) > limit {
        return false;
    }
    let brightness = raw(cx, p, if cx.thundering { 10 } else { cx.sky_darken });
    brightness
        <= match cx.dim.monster_light {
            IntP::Const(v) => v,
            IntP::Uniform(lo, hi) => rnd.int(hi - lo + 1) + lo,
            ref other => rnd.provided(other),
        }
}

fn monster_rule(t: &MobType, cx: &Cx, r: SpawnReason, p: [i32; 3], rnd: &mut impl Rand) -> bool {
    (ignores_light(r) || dark_enough(cx, p, rnd)) && mob_rule(t, cx, r, p)
}

fn tagged_bright(cx: &Cx, p: [i32; 3], t: &str) -> bool {
    is(tag(t), below(cx, p)) && bright_enough(cx, p)
}

fn water_below_above(cx: &Cx, p: [i32; 3]) -> bool {
    fluid::of(below(cx, p)).is_water() && name(cx.view.block(p[0], p[1] + 1, p[2])) == "water"
}

/// `WaterAnimal.checkSurfaceWaterAnimalSpawnRules` (and the ageable water creature copy).
fn surface_water_rule(cx: &Cx, lv: &Level, p: [i32; 3]) -> bool {
    p[1] >= lv.sea_level - 13 && p[1] <= lv.sea_level && water_below_above(cx, p)
}

/// `SpawnPlacements.checkSpawnRules`: the type's registered spawn predicate.
pub fn check_rules(t: &MobType, cx: &Cx, lv: &Level, r: SpawnReason, p: [i32; 3], rnd: &mut impl Rand) -> bool {
    let peaceful = cx.difficulty == Difficulty::Peaceful;
    match t.name {
        "axolotl" => is(tag("axolotls_spawnable_on"), below(cx, p)),
        "cod" | "pufferfish" | "salmon" | "dolphin" | "squid" => surface_water_rule(cx, lv, p),
        "drowned" => {
            if !fluid::of(below(cx, p)).is_water() && !is_spawner(r) {
                return false;
            }
            let biome = cx.view.biome(p[0], p[1], p[2]);
            let can = !peaceful && (ignores_light(r) || dark_enough(cx, p, rnd)) && (is_spawner(r) || fluid::of(cx.view.block(p[0], p[1], p[2])).is_water());
            if can && (is_spawner(r) || r == SpawnReason::Reinforcement) {
                true
            } else if biome_in(biome, "more_frequent_drowned_spawns") {
                rnd.int(15) == 0 && can
            } else {
                rnd.int(40) == 0 && p[1] < lv.sea_level - 5 && can
            }
        }
        "guardian" | "elder_guardian" => {
            (rnd.int(20) == 0 || !can_see_sky_from_below_water(cx, lv, p))
                && !peaceful
                && (is_spawner(r) || fluid::of(cx.view.block(p[0], p[1], p[2])).is_water())
                && fluid::of(below(cx, p)).is_water()
        }
        "tropical_fish" => {
            water_below_above(cx, p)
                && (biome_in(cx.view.biome(p[0], p[1], p[2]), "allows_tropical_fish_spawns_at_any_height") || surface_water_rule(cx, lv, p))
        }
        "armadillo" => tagged_bright(cx, p, "armadillo_spawnable_on"),
        "bat" => {
            if p[1] >= cx.view.height(HM_WORLD_SURFACE, p[0], p[2]) || rnd.bool() || raw(cx, p, cx.sky_darken) > rnd.int(4) {
                return false;
            }
            is(tag("bats_spawnable_on"), below(cx, p)) && mob_rule(t, cx, r, p)
        }
        "blaze" | "breeze" | "zoglin" => mob_rule(t, cx, r, p),
        "camel" => tagged_bright(cx, p, "camels_spawnable_on"),
        "camel_husk" | "husk" | "parched" => monster_rule(t, cx, r, p, rnd) && (is_spawner(r) || can_see_sky(cx, p)),
        "chicken" | "cow" | "donkey" | "happy_ghast" | "horse" | "llama" | "mule" | "pig" | "sheep" | "cat" | "panda" | "trader_llama" => animal_rule(cx, r, p),
        "endermite" | "silverfish" => {
            if !mob_rule(t, cx, r, p) {
                false
            } else if is_spawner(r) {
                true
            } else {
                let c = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
                cx.scene.nearest_player(c, 5.0, |e: &Ent| !e.has(Ent::CREATIVE) && !e.has(Ent::SPECTATOR)).is_none()
            }
        }
        "ender_dragon" | "iron_golem" | "snow_golem" | "villager" | "phantom" | "shulker" | "wandering_trader" => mob_rule(t, cx, r, p),
        "frog" => tagged_bright(cx, p, "frogs_spawnable_on"),
        "frostbite" | "stray" => {
            let ok = monster_rule(t, cx, r, p, rnd);
            if biome_in(cx.view.biome(p[0], p[1], p[2]), "spawns_cold_variants_underground") {
                return ok;
            }
            let mut q = p;
            loop {
                q[1] += 1;
                if name(cx.view.block(q[0], q[1], q[2])) != "powder_snow" {
                    break;
                }
            }
            ok && (is_spawner(r) || can_see_sky(cx, [q[0], q[1] - 1, q[2]]))
        }
        "ghast" => !peaceful && rnd.int(20) == 0 && mob_rule(t, cx, r, p),
        "glow_squid" => p[1] <= lv.sea_level - 33 && raw(cx, p, 0) == 0 && name(cx.view.block(p[0], p[1], p[2])) == "water",
        "goat" => tagged_bright(cx, p, "goats_spawnable_on"),
        "magma_cube" => !peaceful,
        "sulfur_cube" => true,
        "mooshroom" => tagged_bright(cx, p, "mooshrooms_spawnable_on"),
        "nautilus" => p[1] >= lv.sea_level - 25 && p[1] <= lv.sea_level - 5 && water_below_above(cx, p),
        "ocelot" => rnd.int(3) != 0,
        "parrot" => tagged_bright(cx, p, "parrots_spawnable_on"),
        "hoglin" | "piglin" => name(below(cx, p)) != "nether_wart_block",
        // `checkPatrollingMonsterSpawnRules` (`checkAnyLightMonsterSpawnRules`: not in peaceful).
        "pillager" => block_light(cx, p) <= 8 && !peaceful && mob_rule(t, cx, r, p),
        "polar_bear" => {
            if biome_in(cx.view.biome(p[0], p[1], p[2]), "polar_bears_spawn_on_alternate_blocks") {
                bright_enough(cx, p) && is(tag("polar_bears_spawnable_on_alternate"), below(cx, p))
            } else {
                animal_rule(cx, r, p)
            }
        }
        "rabbit" => tagged_bright(cx, p, "rabbits_spawnable_on"),
        "skeleton_horse" => {
            if !is_spawner(r) {
                animal_rule(cx, r, p)
            } else {
                ignores_light(r) || bright_enough(cx, p)
            }
        }
        "slime" => slime_rule(t, cx, lv, r, p, rnd),
        "strider" => {
            let mut q = p;
            loop {
                q[1] += 1;
                if !fluid::of(cx.view.block(q[0], q[1], q[2])).is_lava() {
                    break;
                }
            }
            registry().info(cx.view.block(q[0], q[1], q[2])).has(flag::AIR)
        }
        "turtle" => p[1] < lv.sea_level + 4 && is(block_tags().sand, below(cx, p)) && bright_enough(cx, p),
        "wolf" => tagged_bright(cx, p, "wolves_spawnable_on"),
        "zombified_piglin" => !peaceful && name(below(cx, p)) != "nether_wart_block",
        "fox" => tagged_bright(cx, p, "foxes_spawnable_on"),
        "bogged" | "cave_spider" | "creeper" | "enderman" | "giant" | "skeleton" | "spider" | "witch" | "wither" | "wither_skeleton" | "creaking"
        | "zombie" | "zombie_horse" | "zombie_villager" | "ravager" | "evoker" | "illusioner" | "vex" | "vindicator" | "warden" => {
            monster_rule(t, cx, r, p, rnd)
        }
        _ => true,
    }
}

fn slime_rule(t: &MobType, cx: &Cx, lv: &Level, r: SpawnReason, p: [i32; 3], rnd: &mut impl Rand) -> bool {
    if cx.difficulty == Difficulty::Peaceful {
        return false;
    }
    if is_spawner(r) {
        return mob_rule(t, cx, r, p);
    }
    if biome_in(cx.view.biome(p[0], p[1], p[2]), "allows_surface_slime_spawns") && p[1] > 50 && p[1] < 70 {
        let chance = cx.env_block(Attr::SURFACE_SLIME_SPAWN_CHANCE, p).as_f32();
        if rnd.float() < chance && raw(cx, p, cx.sky_darken) <= rnd.int(8) {
            return mob_rule(t, cx, r, p);
        }
    }
    // The slime chunk test needs a `WorldGenLevel`, which the server level is.
    let _ = lv.worldgen;
    if rnd.int(10) == 0 && slime_chunk(lv.seed, p[0] >> 4, p[2] >> 4) && p[1] < 40 {
        return mob_rule(t, cx, r, p);
    }
    false
}

/// Whether slimes spawn underground in a chunk.
pub fn slime_chunk(seed: i64, cx: i32, cz: i32) -> bool {
    crate::world::worldgen::rand::Random::seed_slime_chunk(cx, cz, seed, 987_234_911).next_int_bound(10) == 0
}

/// `LevelReader.canSeeSkyFromBelowWater`.
fn can_see_sky_from_below_water(cx: &Cx, lv: &Level, p: [i32; 3]) -> bool {
    if p[1] >= lv.sea_level {
        return can_see_sky(cx, p);
    }
    if !can_see_sky(cx, [p[0], lv.sea_level, p[2]]) {
        return false;
    }
    let mut y = lv.sea_level - 1;
    while y > p[1] {
        let info = registry().info(cx.view.block(p[0], y, p[2]));
        if info.dampening > 0 && !info.has(flag::LIQUID) {
            return false;
        }
        y -= 1;
    }
    true
}

// ---------------------------------------------------------------- the new mob

/// `Mob.checkSpawnRules`: pathfinding mobs need a spot they like (not too bright for
/// monsters).
pub fn mob_spawn_rules(m: &Mob, cx: &Cx) -> bool {
    !m.t.is_a(base::PATHFINDERMOB) || m.b.walk_target_value(m, cx, m.block_pos()) >= 0.0
}

/// No living entity (or one spawned this tick) overlaps the mob (`isUnobstructed`).
fn unobstructed(m: &Mob, cx: &Cx, fresh: Option<&[Aabb]>) -> bool {
    let Some(fresh) = fresh else { return true };
    let bb = m.bb();
    !cx.scene.touching(&bb).any(|e| e.living() && e.id != m.id && !e.has(Ent::SPECTATOR)) && !fresh.iter().any(|b| b.intersects(&bb))
}

/// `Mob.checkSpawnObstruction` and its overrides. `fresh`: who came this tick; `None` for the
/// animals of new land, where nobody sees the others (`WorldGenRegion.getEntities` is empty):
/// two of a herd may stand on one spot.
pub fn spawn_obstruction_ok(m: &Mob, cx: &Cx, fresh: Option<&[Aabb]>) -> bool {
    let liquid = || super::motion::contains_liquid(cx.view, &m.bb());
    let t = m.t;
    if t.is_a(base::WATERANIMAL) || t.is_a(base::AGEABLEWATERCREATURE) {
        return unobstructed(m, cx, fresh);
    }
    match t.name {
        "axolotl" | "nautilus" | "zombie_nautilus" | "strider" | "guardian" | "elder_guardian" | "drowned" => unobstructed(m, cx, fresh),
        "ravager" => !liquid(),
        "ocelot" => {
            if !unobstructed(m, cx, fresh) || liquid() {
                return false;
            }
            let p = m.block_pos();
            let below = cx.view.block(p[0], p[1] - 1, p[2]);
            // Vanilla compares with the level's sea level; the mob context has the dimension's.
            p[1] >= cx.sea_level && (name(below) == "grass_block" || is(block_tags().leaves, below))
        }
        "iron_golem" => {
            let p = m.block_pos();
            // `entityCanStandOn`: a full top face.
            behavior::sturdy(cx.view.block(p[0], p[1] - 1, p[2]), 1, behavior::Support::Full)
                && (1..3).all(|i| valid_empty(t, cx.view.block(p[0], p[1] + i, p[2]), false))
                && valid_empty(t, cx.view.block(p[0], p[1], p[2]), true)
                && unobstructed(m, cx, fresh)
        }
        "warden" => !liquid() && unobstructed(m, cx, fresh) && !super::view::has_collision(cx.view, &m.bb()),
        _ => !liquid() && unobstructed(m, cx, fresh),
    }
}

/// `Mob.getMaxSpawnClusterSize`.
pub fn max_cluster(m: &Mob) -> i32 {
    match m.t.name {
        "wolf" => 8,
        "salmon" => 5,
        "happy_ghast" | "ghast" | "pillager" => 1,
        _ if m.t.is_a(base::ABSTRACTHORSE) => 6,
        _ if m.t.is_a(base::ABSTRACTFISH) => 8,
        _ => 4,
    }
}

/// `Mob.isMaxGroupSizeReached` (tropical fish that do not school spawn alone).
pub fn group_full(m: &Mob, size: i32) -> bool {
    m.b.spawn_group_full(m, size)
}

// ---------------------------------------------------------------- finalizeSpawn

/// `SpawnGroupData` shared by the mobs of one spawn group.
#[derive(Clone, Debug, Default)]
pub struct Group {
    /// The group data exists (vanilla's non-null check).
    pub started: bool,
    /// `AgeableMobGroupData`.
    pub ageable: bool,
    pub size: i32,
    pub baby: bool,
    pub baby_chance: f32,
    /// Type data a group shares (a horse's colour, a fox's type, a llama's variant...).
    pub variant: i32,
    pub flag: bool,
    /// `SchoolSpawnGroupData.leader`: the first fish of a school.
    pub leader: Option<i32>,
}

impl Group {
    /// `new AgeableMobGroupData(shouldSpawnBaby, babySpawnChance)`.
    pub fn ageable(baby: bool, baby_chance: f32) -> Group {
        Group { started: true, ageable: true, size: 0, baby, baby_chance, variant: 0, flag: false, leader: None }
    }
}

/// Vanilla `AgeableMob.finalizeSpawn` and `Mob.finalizeSpawn`: babies in groups, a random
/// follow range bonus and left-handedness. Types call it from their own `finalize_spawn`.
pub fn finalize_base(m: &mut Mob, cx: &mut Cx, group: &mut Group) {
    let _ = cx;
    if m.t.is_a(base::AGEABLEMOB) {
        if !group.started {
            *group = Group::ageable(true, 0.05);
        }
        if group.ageable && group.baby && group.size > 0 && m.rng.float() <= group.baby_chance {
            m.set_baby_age(m.b.baby_start_age());
        }
        group.size += 1;
    }
    if m.attrs.has(attr::FOLLOW_RANGE) && m.attrs.modifier(attr::FOLLOW_RANGE, "minecraft:random_spawn_bonus").is_none() {
        let bonus = m.rng.triangle(0.0, 0.11485000000000001);
        m.attrs.set_modifier(attr::FOLLOW_RANGE, "minecraft:random_spawn_bonus", bonus, 1);
    }
    let left = m.rng.float() < 0.05;
    m.set_left_handed(left);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plains_spawns() {
        let plains = registry().biome("plains").unwrap();
        let all = biome_settings(Dim::Overworld, None);
        let s = &all[plains as usize];
        let c = s.mobs(Category::Creature);
        assert_eq!(c.total, 12 + 10 + 10 + 8 + 5 + 1);
        let horse = super::super::types::by_name("horse").unwrap();
        assert!(c.entries.iter().any(|e| e.ty == horse && e.count == Count::Uniform(2, 6) && e.weight == 5));
        assert!(s.mobs(Category::Monster).total > 0);
        assert!(s.mobs(Category::WaterCreature).is_empty());
        let probability = |b: u8| envattr::in_worldgen(Dim::Overworld, Attr::CREATURE_WORLD_GEN_SPAWN_PROBABILITY, b).as_f32();
        assert_eq!((probability(plains), probability(registry().biome("snowy_plains").unwrap())), (0.1, 0.07));
        let nether = biome_settings(Dim::Nether, None);
        let ssv = &nether[registry().biome("soul_sand_valley").unwrap() as usize];
        assert!(ssv.cost(super::super::types::by_name("ghast").unwrap()).is_some());
    }

    #[test]
    fn weighted_pick() {
        let l = List { entries: vec![Entry { ty: 1, own: None, count: Count::Const(1), weight: 3 }, Entry { ty: 2, own: None, count: Count::Const(1), weight: 1 }], total: 4 };
        struct Seq(Vec<i32>);
        impl Rand for Seq {
            fn int(&mut self, _n: i32) -> i32 {
                self.0.remove(0)
            }
            fn float(&mut self) -> f32 {
                0.0
            }
            fn bool(&mut self) -> bool {
                false
            }
        }
        let mut r = Seq(vec![0, 2, 3]);
        assert_eq!(l.random(&mut r).unwrap().ty, 1);
        assert_eq!(l.random(&mut r).unwrap().ty, 1);
        assert_eq!(l.random(&mut r).unwrap().ty, 2);
    }

    #[test]
    fn slime_chunks() {
        // Known slime chunks for seed 0 (vanilla seedSlimeChunk).
        let found: Vec<(i32, i32)> = (-8..8).flat_map(|x| (-8..8).map(move |z| (x, z))).filter(|&(x, z)| slime_chunk(0, x, z)).collect();
        assert!(!found.is_empty() && found.len() < 64);
    }
}
