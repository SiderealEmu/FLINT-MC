//! Advancement criteria triggers (vanilla `CriteriaTriggers` and each trigger's
//! `TriggerInstance`). Every criterion's conditions are read once per advancement set;
//! the game calls one of the `adv_*` functions below when the event happens, and each
//! listening criterion (its advancement and itself not done yet) whose conditions match
//! is awarded (`SimpleCriterionTrigger.trigger`: the trigger's own test, then `player`).

use super::predicate::LootCtx;
use super::*;
use crate::game::advancement::Tree;
use crate::game::item::ItemStack;
use crate::game::predicate::{self as pred, Bounds, Cond, DamagePred, Distance, DmgSrcPred, EffectPred, Holders, ItemPred, LocPred, StateMatch, json_tag};
use crate::nbt::Tag;
use crate::world::dim::Dim;

/// Trigger types of 26.4.1 (registry `minecraft:trigger_type`).
pub(super) const TRIGGERS: [&str; 58] = [
    "allay_drop_item_on_block", "any_block_use", "avoid_vibration", "bee_nest_destroyed", "bred_animals", "brewed_potion", "changed_dimension", "channeled_lightning",
    "construct_beacon", "consume_item", "crafter_recipe_crafted", "cured_zombie_villager", "default_block_use", "effects_changed", "enchanted_item", "enter_block",
    "entity_hurt_player", "entity_killed_player", "fall_after_explosion", "fall_from_height", "filled_bucket", "fishing_rod_hooked", "hero_of_the_village", "impossible",
    "inventory_changed", "item_durability_changed", "item_used_on_block", "kill_mob_near_sculk_catalyst", "killed_by_arrow", "levitation", "lightning_strike", "location",
    "nether_travel", "placed_block", "player_generates_container_loot", "player_hurt_entity", "player_interacted_with_entity", "player_killed_entity", "player_sheared_equipment",
    "recipe_crafted", "recipe_unlocked", "ride_entity_in_lava", "shot_crossbow", "slept_in_bed", "slide_down_block", "spear_mobs", "started_riding", "summoned_entity",
    "tame_animal", "target_hit", "thrown_item_picked_up_by_entity", "thrown_item_picked_up_by_player", "tick", "used_ender_eye", "used_totem", "using_item", "villager_trade",
    "voluntary_exile",
];

const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// A trigger's index in `TRIGGERS` (checked when compiling).
const fn idx(name: &str) -> usize {
    let mut i = 0;
    while i < TRIGGERS.len() {
        if same(TRIGGERS[i], name) {
            return i;
        }
        i += 1;
    }
    panic!("unknown trigger")
}

/// The triggers the game fires, by name.
#[allow(dead_code)]
pub(in crate::game::sim) mod kind {
    use super::idx;
    pub const ALLAY_DROP_ITEM_ON_BLOCK: usize = idx("allay_drop_item_on_block");
    pub const ANY_BLOCK_USE: usize = idx("any_block_use");
    pub const AVOID_VIBRATION: usize = idx("avoid_vibration");
    pub const BEE_NEST_DESTROYED: usize = idx("bee_nest_destroyed");
    pub const BRED_ANIMALS: usize = idx("bred_animals");
    pub const BREWED_POTION: usize = idx("brewed_potion");
    pub const CHANGED_DIMENSION: usize = idx("changed_dimension");
    pub const CHANNELED_LIGHTNING: usize = idx("channeled_lightning");
    pub const CONSTRUCT_BEACON: usize = idx("construct_beacon");
    pub const CONSUME_ITEM: usize = idx("consume_item");
    pub const CRAFTER_RECIPE_CRAFTED: usize = idx("crafter_recipe_crafted");
    pub const CURED_ZOMBIE_VILLAGER: usize = idx("cured_zombie_villager");
    pub const DEFAULT_BLOCK_USE: usize = idx("default_block_use");
    pub const EFFECTS_CHANGED: usize = idx("effects_changed");
    pub const ENCHANTED_ITEM: usize = idx("enchanted_item");
    pub const ENTER_BLOCK: usize = idx("enter_block");
    pub const ENTITY_HURT_PLAYER: usize = idx("entity_hurt_player");
    pub const ENTITY_KILLED_PLAYER: usize = idx("entity_killed_player");
    pub const FALL_AFTER_EXPLOSION: usize = idx("fall_after_explosion");
    pub const FALL_FROM_HEIGHT: usize = idx("fall_from_height");
    pub const FILLED_BUCKET: usize = idx("filled_bucket");
    pub const FISHING_ROD_HOOKED: usize = idx("fishing_rod_hooked");
    pub const HERO_OF_THE_VILLAGE: usize = idx("hero_of_the_village");
    pub const IMPOSSIBLE: usize = idx("impossible");
    pub const INVENTORY_CHANGED: usize = idx("inventory_changed");
    pub const ITEM_DURABILITY_CHANGED: usize = idx("item_durability_changed");
    pub const ITEM_USED_ON_BLOCK: usize = idx("item_used_on_block");
    pub const KILL_MOB_NEAR_SCULK_CATALYST: usize = idx("kill_mob_near_sculk_catalyst");
    pub const KILLED_BY_ARROW: usize = idx("killed_by_arrow");
    pub const LEVITATION: usize = idx("levitation");
    pub const LIGHTNING_STRIKE: usize = idx("lightning_strike");
    pub const LOCATION: usize = idx("location");
    pub const NETHER_TRAVEL: usize = idx("nether_travel");
    pub const PLACED_BLOCK: usize = idx("placed_block");
    pub const PLAYER_GENERATES_CONTAINER_LOOT: usize = idx("player_generates_container_loot");
    pub const PLAYER_HURT_ENTITY: usize = idx("player_hurt_entity");
    pub const PLAYER_INTERACTED_WITH_ENTITY: usize = idx("player_interacted_with_entity");
    pub const PLAYER_KILLED_ENTITY: usize = idx("player_killed_entity");
    pub const PLAYER_SHEARED_EQUIPMENT: usize = idx("player_sheared_equipment");
    pub const RECIPE_CRAFTED: usize = idx("recipe_crafted");
    pub const RECIPE_UNLOCKED: usize = idx("recipe_unlocked");
    pub const RIDE_ENTITY_IN_LAVA: usize = idx("ride_entity_in_lava");
    pub const SHOT_CROSSBOW: usize = idx("shot_crossbow");
    pub const SLEPT_IN_BED: usize = idx("slept_in_bed");
    pub const SLIDE_DOWN_BLOCK: usize = idx("slide_down_block");
    pub const SPEAR_MOBS: usize = idx("spear_mobs");
    pub const STARTED_RIDING: usize = idx("started_riding");
    pub const SUMMONED_ENTITY: usize = idx("summoned_entity");
    pub const TAME_ANIMAL: usize = idx("tame_animal");
    pub const TARGET_HIT: usize = idx("target_hit");
    pub const THROWN_ITEM_PICKED_UP_BY_ENTITY: usize = idx("thrown_item_picked_up_by_entity");
    pub const THROWN_ITEM_PICKED_UP_BY_PLAYER: usize = idx("thrown_item_picked_up_by_player");
    pub const TICK: usize = idx("tick");
    pub const USED_ENDER_EYE: usize = idx("used_ender_eye");
    pub const USED_TOTEM: usize = idx("used_totem");
    pub const USING_ITEM: usize = idx("using_item");
    pub const VILLAGER_TRADE: usize = idx("villager_trade");
    pub const VOLUNTARY_EXILE: usize = idx("voluntary_exile");
}

// ---------------------------------------------------------------- conditions

/// How a condition field is written.
#[derive(Clone, Copy)]
enum K {
    /// `Holder<LootItemCondition>`: a predicate id or an inline condition.
    Cond,
    /// A list of those (`victims`).
    Conds,
    Item,
    Items,
    /// `MinMaxBounds.Ints` / `Doubles`.
    Bounds,
    /// A plain integer (`spear_mobs` count).
    Int,
    Blocks,
    State,
    Dim,
    /// A required set of ids (`recipes`, `loot_tables`).
    Ids,
    /// An optional set of ids (`potion`).
    OptIds,
    Effects,
    Damage,
    Source,
    Distance,
    Location,
    Slots,
}

/// One parsed condition field.
#[derive(Debug)]
pub(in crate::game::sim) enum F {
    Cond(Cond),
    Conds(Vec<Cond>),
    Item(ItemPred),
    Items(Vec<ItemPred>),
    Bounds(Bounds),
    Int(i32),
    Holders(Holders),
    State(Vec<(String, StateMatch)>),
    Id(String),
    Effects(Vec<(String, EffectPred)>),
    Damage(DamagePred),
    Source(DmgSrcPred),
    Distance(Distance),
    /// Boxed, as it is much larger than the others.
    Location(Box<LocPred>),
    /// occupied, full, empty
    Slots([Bounds; 3]),
}

/// Each trigger's condition fields besides `player` (its `TriggerInstance.CODEC`).
fn schema(trigger: &str) -> &'static [(&'static str, K)] {
    use K::*;
    match trigger {
        "player_killed_entity" | "entity_killed_player" | "kill_mob_near_sculk_catalyst" => &[("entity", Cond), ("killing_blow", Source)],
        "enter_block" | "slide_down_block" => &[("blocks", Blocks), ("state", State)],
        "inventory_changed" => &[("slots", Slots), ("items", Items)],
        "recipe_unlocked" => &[("recipes", Ids)],
        "recipe_crafted" | "crafter_recipe_crafted" => &[("recipes", Ids), ("ingredients", Items)],
        "player_hurt_entity" => &[("damage", Damage), ("entity", Cond)],
        "entity_hurt_player" => &[("damage", Damage)],
        "enchanted_item" => &[("item", Item), ("levels", Bounds)],
        "filled_bucket" | "consume_item" | "used_totem" | "using_item" | "shot_crossbow" => &[("item", Item)],
        "brewed_potion" => &[("potion", OptIds)],
        "construct_beacon" => &[("level", Bounds)],
        "used_ender_eye" => &[("distance", Bounds)],
        "summoned_entity" | "tame_animal" => &[("entity", Cond)],
        "bred_animals" => &[("parent", Cond), ("partner", Cond), ("child", Cond)],
        "cured_zombie_villager" => &[("zombie", Cond), ("villager", Cond)],
        "villager_trade" => &[("villager", Cond), ("item", Item)],
        "item_durability_changed" => &[("item", Item), ("durability", Bounds), ("delta", Bounds)],
        "levitation" => &[("distance", Distance), ("duration", Bounds)],
        "changed_dimension" => &[("from", Dim), ("to", Dim)],
        "placed_block" | "item_used_on_block" | "allay_drop_item_on_block" | "default_block_use" | "any_block_use" => &[("location", Cond)],
        "effects_changed" => &[("effects", Effects), ("source", Cond)],
        "nether_travel" | "fall_from_height" | "ride_entity_in_lava" => &[("start_position", Location), ("distance", Distance)],
        "fall_after_explosion" => &[("start_position", Location), ("distance", Distance), ("cause", Cond)],
        "fishing_rod_hooked" => &[("rod", Item), ("entity", Cond), ("item", Item)],
        "channeled_lightning" => &[("victims", Conds)],
        "spear_mobs" => &[("count", Int)],
        "killed_by_arrow" => &[("victims", Conds), ("unique_entity_types", Bounds), ("fired_from_weapon", Item)],
        "bee_nest_destroyed" => &[("blocks", Blocks), ("state", State), ("item", Item), ("num_bees_inside", Bounds)],
        "target_hit" => &[("signal_strength", Bounds), ("projectile", Cond)],
        "player_generates_container_loot" => &[("loot_tables", Ids)],
        "thrown_item_picked_up_by_entity" | "thrown_item_picked_up_by_player" | "player_interacted_with_entity" | "player_sheared_equipment" => &[("item", Item), ("entity", Cond)],
        "lightning_strike" => &[("lightning", Cond), ("bystander", Cond)],
        _ => &[],
    }
}

fn ns(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

fn ids(t: &Tag) -> Result<Holders, String> {
    match t {
        Tag::String(s) => Ok(Holders(vec![ns(s)])),
        Tag::List(_, l) => l.iter().map(|x| x.as_str().map(ns).ok_or_else(|| "Not a string".to_string())).collect::<Result<_, _>>().map(Holders),
        _ => Err("Not a string or list".into()),
    }
}

/// Without the room a collected list keeps to grow: there are thousands of these.
fn exact<T>(mut l: Vec<T>) -> Vec<T> {
    l.shrink_to_fit();
    l
}

fn field(k: K, t: &Tag) -> Result<F, String> {
    Ok(match k {
        K::Cond => F::Cond(pred::condition(t)?),
        K::Conds => match t {
            Tag::List(_, l) => F::Conds(exact(l.iter().map(pred::condition).collect::<Result<_, _>>()?)),
            _ => return Err("Not a list".into()),
        },
        K::Item => F::Item(pred::item_pred(t)?),
        K::Items => match t {
            Tag::List(_, l) => F::Items(exact(l.iter().map(pred::item_pred).collect::<Result<_, _>>()?)),
            _ => return Err("Not a list".into()),
        },
        K::Bounds => F::Bounds(pred::bounds(t)?),
        K::Int => F::Int(t.as_i64().ok_or("Not a number")? as i32),
        K::Blocks => F::Holders(pred::holder_set(t, "block")?),
        K::State => F::State(pred::state_properties(t)?),
        K::Dim => F::Id(ns(t.as_str().ok_or("Not a string")?)),
        K::Ids | K::OptIds => F::Holders(ids(t)?),
        K::Effects => F::Effects(pred::effects(t)?),
        K::Damage => F::Damage(pred::damage(t)?),
        K::Source => F::Source(pred::damage_source(t)?),
        K::Distance => F::Distance(pred::distance(t)?),
        K::Location => F::Location(Box::new(pred::location(t)?)),
        K::Slots => {
            let Tag::Compound(c) = t else { return Err("Not a map".into()) };
            let b = |k: &str| c.get(k).map(pred::bounds).transpose().map(Option::unwrap_or_default);
            F::Slots([b("occupied")?, b("full")?, b("empty")?])
        }
    })
}

/// One criterion that a trigger can award.
#[derive(Debug)]
pub(in crate::game::sim) struct Crit {
    pub adv: usize,
    /// Its place among the advancement's criteria.
    pub place: usize,
    /// Its number among all criteria (`Advancement::first` + `place`).
    pub number: u32,
    player: Option<Box<Cond>>,
    f: Vec<(&'static str, F)>,
}

impl Crit {
    fn get(&self, k: &str) -> Option<&F> {
        self.f.iter().find(|x| x.0 == k).map(|x| &x.1)
    }
    pub fn cond(&self, k: &str) -> Option<&Cond> {
        match self.get(k) {
            Some(F::Cond(c)) => Some(c),
            _ => None,
        }
    }
    pub fn conds(&self, k: &str) -> &[Cond] {
        match self.get(k) {
            Some(F::Conds(c)) => c,
            _ => &[],
        }
    }
    pub fn item(&self, k: &str) -> Option<&ItemPred> {
        match self.get(k) {
            Some(F::Item(c)) => Some(c),
            _ => None,
        }
    }
    pub fn items(&self, k: &str) -> &[ItemPred] {
        match self.get(k) {
            Some(F::Items(c)) => c,
            _ => &[],
        }
    }
    pub fn bounds(&self, k: &str) -> Bounds {
        match self.get(k) {
            Some(F::Bounds(b)) => *b,
            _ => Bounds::default(),
        }
    }
    pub fn holders(&self, k: &str) -> Option<&Holders> {
        match self.get(k) {
            Some(F::Holders(h)) => Some(h),
            _ => None,
        }
    }
    pub fn id(&self, k: &str) -> Option<&str> {
        match self.get(k) {
            Some(F::Id(s)) => Some(s),
            _ => None,
        }
    }
    pub fn int(&self, k: &str) -> Option<i32> {
        match self.get(k) {
            Some(F::Int(v)) => Some(*v),
            _ => None,
        }
    }
    fn state(&self) -> &[(String, StateMatch)] {
        match self.get("state") {
            Some(F::State(s)) => s,
            _ => &[],
        }
    }
    fn distance(&self) -> Option<&Distance> {
        match self.get("distance") {
            Some(F::Distance(d)) => Some(d),
            _ => None,
        }
    }
    fn location(&self, k: &str) -> Option<&LocPred> {
        match self.get(k) {
            Some(F::Location(l)) => Some(l),
            _ => None,
        }
    }
}

/// Every criterion of the loaded advancements, by trigger, with lookups for the busy ones.
#[derive(Default)]
pub(in crate::game::sim) struct Triggers {
    by: Vec<Vec<Crit>>,
    /// inventory_changed criteria with one item predicate naming items: the item id they
    /// can match (vanilla tests only the changed stack then) -> criteria.
    inv_by_item: HashMap<u16, Vec<u32>>,
    /// The other inventory_changed criteria (slot counts, several items).
    inv_rest: Vec<u32>,
    /// recipe_unlocked criteria by recipe id.
    recipe: HashMap<String, Vec<u32>>,
}

impl Triggers {
    pub fn get(&self, t: usize) -> &[Crit] {
        self.by.get(t).map_or(&[], Vec::as_slice)
    }
}

/// Read one criterion's conditions (`Criterion.CODEC`): its trigger and what it tests. None
/// if nothing can fire it. A criterion whose conditions can't be read never fires (vanilla
/// would refuse the whole advancement).
pub(super) fn read(id: &str, name: &str, place: usize, c: &serde_json::Value) -> Option<(usize, Crit)> {
    let trigger = c.get("trigger").and_then(|t| t.as_str()).unwrap_or_default();
    let short = trigger.strip_prefix("minecraft:").unwrap_or(trigger);
    let k = TRIGGERS.iter().position(|x| *x == short)?;
    if k == kind::IMPOSSIBLE {
        return None;
    }
    match parse_crit(place, short, c.get("conditions")) {
        Ok(crit) => Some((k, crit)),
        Err(e) => {
            log::warn!("Criterion {name} of advancement {id} can't be read, so it will never be earned: {e}");
            None
        }
    }
}

/// Every criterion that `read` gave, by advancement id, sorted by trigger.
pub(super) fn build(tree: &Tree, mut read: HashMap<String, Vec<(usize, Crit)>>) -> Triggers {
    let mut t = Triggers { by: (0..TRIGGERS.len()).map(|_| Vec::new()).collect(), ..Default::default() };
    for (i, a) in tree.list.iter().enumerate() {
        for (k, mut c) in read.remove(&a.id).unwrap_or_default() {
            c.adv = i;
            c.number = a.first + c.place as u32;
            t.by[k].push(c);
        }
    }
    t.by.iter_mut().for_each(Vec::shrink_to_fit);
    for (n, c) in t.by[kind::INVENTORY_CHANGED].iter().enumerate() {
        let items = c.items("items");
        let named = match items {
            [one] => one.items.as_ref().map(|h| h.0.iter().filter_map(|id| crate::data::items::item_id(crate::command::reader::short_id(id))).collect::<Vec<_>>()),
            _ => None,
        };
        match named {
            Some(list) => {
                for id in list {
                    t.inv_by_item.entry(id).or_default().push(n as u32);
                }
            }
            None => t.inv_rest.push(n as u32),
        }
    }
    for (n, c) in t.by[kind::RECIPE_UNLOCKED].iter().enumerate() {
        for r in c.holders("recipes").map_or(&[][..], |h| &h.0) {
            t.recipe.entry(r.clone()).or_default().push(n as u32);
        }
    }
    t
}

fn parse_crit(place: usize, trigger: &str, conditions: Option<&serde_json::Value>) -> Result<Crit, String> {
    let empty = serde_json::Map::new();
    let obj = match conditions {
        None | Some(serde_json::Value::Null) => &empty,
        Some(serde_json::Value::Object(o)) => o,
        Some(_) => return Err("conditions are not an object".into()),
    };
    let player = match obj.get("player") {
        Some(v) => Some(Box::new(pred::condition(&json_tag(v)).map_err(|e| format!("player: {e}"))?)),
        None => None,
    };
    let mut f = Vec::new();
    for (key, k) in schema(trigger) {
        match obj.get(*key) {
            Some(v) => f.push((*key, field(*k, &json_tag(v)).map_err(|e| format!("{key}: {e}"))?)),
            None if matches!(k, K::Ids) => return Err(format!("No key {key}")),
            None => {}
        }
    }
    Ok(Crit { adv: 0, place, number: 0, player, f: exact(f) })
}

fn state_matches(state: u16, props: &[(String, StateMatch)]) -> bool {
    let r = crate::data::blocks::registry();
    props.iter().all(|(k, m)| match r.prop(state, k) {
        None => false,
        Some(v) => match m {
            StateMatch::Exact(x) => v == x,
            StateMatch::Range(lo, hi) => {
                let n = |s: &str| s.parse::<i64>().ok();
                match (n(v), lo.as_deref().map(n), hi.as_deref().map(n)) {
                    (Some(v), lo, hi) => lo.flatten().is_none_or(|l| v >= l) && hi.flatten().is_none_or(|h| v <= h),
                    _ => lo.as_deref().is_none_or(|l| v >= l) && hi.as_deref().is_none_or(|h| v <= h),
                }
            }
        },
    })
}

// ---------------------------------------------------------------- watching

/// What the triggers that compare the player with the last tick remember (vanilla keeps
/// these in `ServerPlayer`: `enteredNetherPosition`, `levitationStartPos`,
/// `startingToFallPosition`, `enteredLavaOnVehiclePosition`).
#[derive(Default)]
pub(in crate::game::sim) struct Track {
    /// Set after the first look (nothing fires for what the player had on joining).
    seen: bool,
    dim: Option<Dim>,
    pos: [f64; 3],
    dead: bool,
    /// The recipes the player knew at the last look (recipe_unlocked fires for new ones).
    pub recipes: std::collections::HashSet<u16>,
    /// (effect, amplifier, ambient, particles, icon) of each running effect.
    effects: Vec<(u8, u8, bool, bool, bool)>,
    nether_entry: Option<[f64; 3]>,
    levitation: Option<([f64; 3], u32)>,
    fall_start: Option<[f64; 3]>,
    lava_start: Option<[f64; 3]>,
    /// `currentExplosionImpactPos`: the last blast that hit the player, until a fall starts.
    explosion: Option<Impact>,
    /// The server's own `deltaMovement.y` for the player (see `adv_honey_slide`).
    fall_dy: f64,
}

/// Where a blast hit the player, and which fall_after_explosion criteria its cause passed
/// (the cause, a wind charge or a creeper, is gone by the time the fall starts).
pub(in crate::game::sim) struct Impact {
    at: [f64; 3],
    trig: Arc<Triggers>,
    causes: Vec<usize>,
}

/// A trigger to fire at the end of the tick.
pub(in crate::game::sim) enum Later {
    Bred { id: i32, parent: i32, partner: i32, child: Option<i32> },
    TargetHit { id: i32, projectile: i32, signal: i32 },
    Lightning { id: i32, bolt: i32, bystanders: Vec<i32> },
    Explosion { id: i32, at: [f64; 3], cause: i32 },
}

// ---------------------------------------------------------------- firing

/// What the trigger hands its matcher: the event's data.
pub(in crate::game::sim) struct Ev<'a> {
    pub player: i32,
    /// The player's position (the origin of every entity condition).
    pub pos: [f64; 3],
    pub crit: &'a Crit,
}

impl Sim {
    fn adv_listening(&self, id: i32, c: &Crit) -> bool {
        self.cmd.adv.listening(id, c.adv, c.number)
    }

    /// `SimpleCriterionTrigger.trigger`: award every listening criterion of trigger `t`
    /// (or of those listed in `only`) that passes `test` and then its `player` condition.
    /// Conditions are tested in the player's level.
    fn fire(&mut self, id: i32, t: usize, only: Option<&[u32]>, test: impl Fn(&Sim, &Ev) -> bool) {
        let trig = self.cmd.adv.trig.clone();
        let list = trig.get(t);
        if list.is_empty() || !self.cmd.adv.has_player(id) {
            return;
        }
        let due: Vec<usize> = self.in_ent_level(id, |s| {
            let Some(pos) = s.players.get(&id).map(|p| [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z]) else { return Vec::new() };
            let ctx = LootCtx { this: Some(id), origin: Some(pos), ..Default::default() };
            let mut out = Vec::new();
            let mut check = |n: usize| {
                let c = &list[n];
                if s.adv_listening(id, c) && test(s, &Ev { player: id, pos, crit: c }) && c.player.as_ref().is_none_or(|pc| s.test_cond(pc, &ctx, 0)) {
                    out.push(n);
                }
            };
            match only {
                Some(l) => l.iter().for_each(|&n| check(n as usize)),
                None => (0..list.len()).for_each(&mut check),
            }
            out
        });
        for n in due {
            self.award(id, list[n].adv, list[n].place);
        }
    }

    /// Whether some criterion of trigger `t` listens to player `id` (skip costly work).
    pub(in crate::game::sim) fn adv_wants(&self, id: i32, t: usize) -> bool {
        self.cmd.adv.trig.get(t).iter().any(|c| self.adv_listening(id, c))
    }

    /// An entity condition (`EntityPredicate.createContext(player, entity)`): the entity
    /// is `this`, the player's position the origin. A condition with no entity fails.
    pub(in crate::game::sim) fn adv_entity_ok(&self, c: Option<&Cond>, pos: [f64; 3], entity: Option<i32>) -> bool {
        match (c, entity) {
            (None, _) => true,
            (Some(c), Some(e)) => self.test_cond(c, &LootCtx { this: Some(e), origin: Some(pos), ..Default::default() }, 0),
            (Some(_), None) => false,
        }
    }

    fn adv_item_ok(&self, p: Option<&ItemPred>, stack: &ItemStack) -> bool {
        p.is_none_or(|p| self.item_pred_matches(p, stack))
    }

    // ---------- triggers without data ----------

    /// Triggers that test only the player: tick, location, slept_in_bed,
    /// hero_of_the_village, voluntary_exile, avoid_vibration, started_riding.
    pub(in crate::game::sim) fn adv_player(&mut self, id: i32, t: usize) {
        self.fire(id, t, None, |_, _| true);
    }

    /// Every tick (`ServerPlayer.tick` and `doTick`): tick, levitation, location every 20
    /// ticks of the player's life, the blocks the player is inside, and what changed since
    /// the last tick (dimension, effects, falls, lava rides, recipes learned).
    pub(super) fn adv_player_tick(&mut self, id: i32) {
        let worn = self.players.get_mut(&id).map(|p| std::mem::take(&mut p.wear_later)).unwrap_or_default();
        for (stack, damage) in worn {
            self.adv_durability(id, &stack, damage);
        }
        self.adv_player(id, kind::TICK);
        self.adv_watch(id);
        let Some(age) = self.players.get(&id).map(|p| p.age) else { return };
        if age % 20 == 0 {
            self.adv_player(id, kind::LOCATION);
        }
        self.in_ent_level(id, |s| {
            s.adv_enter_blocks(id);
            s.adv_honey_slide(id);
        });
        self.adv_new_recipes(id);
    }

    /// Compare the player with the last tick and fire what changed.
    fn adv_watch(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let (dim, dead, age, health, fall, vehicle) = (p.snap.dim, p.dead, p.age, p.health, p.fall_distance, p.vehicle);
        let effects: Vec<_> = p.effects.iter().map(|e| (e.id, e.amplifier, e.ambient, e.particles, e.icon)).collect();
        let levitating = p.effects.iter().any(|e| e.id == crate::game::effect::LEVITATION);
        let vehicle_in_lava = vehicle.is_some_and(|v| self.mob_in_lava(v));
        let Some(t) = self.cmd.adv.track(id) else { return };
        let first = !t.seen;
        t.seen = true;
        let (old_dim, old_pos, was_dead) = (t.dim.replace(dim), std::mem::replace(&mut t.pos, pos), std::mem::replace(&mut t.dead, dead));
        let effects_changed = !first && t.effects != effects;
        t.effects = effects;
        // `onEffectAdded` / `onEffectsRemoved` for levitation.
        match (levitating, t.levitation) {
            (true, None) => t.levitation = Some((pos, age)),
            (false, Some(_)) => t.levitation = None,
            _ => {}
        }
        let levitation = t.levitation;
        // `trackStartFallingPosition` / `resetFallDistance`.
        let mut landed = None;
        let mut blast = None;
        if fall > 0.0 {
            if t.fall_start.is_none() {
                t.fall_start = Some(pos);
                blast = t.explosion.take().filter(|b| b.at[1] <= pos[1]);
            }
        } else if let Some(start) = t.fall_start.take() {
            if health > 0.0 {
                landed = Some(start);
            }
        }
        // `trackEnteredOrExitedLavaOnVehicle`.
        let mut lava_ride = None;
        if vehicle_in_lava {
            match t.lava_start {
                None => t.lava_start = Some(pos),
                Some(start) => lava_ride = Some(start),
            }
        } else {
            t.lava_start = None;
        }
        // A trip to another dimension (not a respawn there: vanilla makes a new player).
        if let Some(from) = old_dim.filter(|d| *d != dim && !was_dead && !first) {
            self.adv_changed_dimension(id, from, dim, old_pos);
        }
        if effects_changed {
            let source = self.players.get_mut(&id).and_then(|p| p.effect_source.take());
            self.adv_effects_changed(id, source);
        }
        if let Some((start, since)) = levitation {
            self.adv_levitation(id, start, age.wrapping_sub(since) as i32);
        }
        if let Some(b) = blast {
            self.adv_fall_after_explosion(id, &b);
        }
        if let Some(start) = landed {
            self.adv_distance(id, kind::FALL_FROM_HEIGHT, start);
        }
        if let Some(start) = lava_ride {
            self.adv_distance(id, kind::RIDE_ENTITY_IN_LAVA, start);
        }
    }

    /// `Entity.isInLava` for a vehicle: lava in a block its box touches.
    fn mob_in_lava(&self, id: i32) -> bool {
        let Some(m) = self.mobs.list.get(&id) else { return false };
        let (w, h) = (m.t.width as f64 / 2.0 - 0.001, m.t.height as f64 - 0.001);
        let r = crate::data::blocks::registry();
        for x in (m.pos[0] - w).floor() as i32..=(m.pos[0] + w).floor() as i32 {
            for y in (m.pos[1] + 0.001).floor() as i32..=(m.pos[1] + h).floor() as i32 {
                for z in (m.pos[2] - w).floor() as i32..=(m.pos[2] + w).floor() as i32 {
                    if r.block_of(self.world.get_block(x, y, z)).name == "lava" {
                        return true;
                    }
                }
            }
        }
        false
    }

    // ---------- inventory and recipes ----------

    /// `InventoryChangeTrigger`, once for each changed slot of the player's inventory
    /// (bits of `mask`: main, armor and offhand slots).
    pub(in crate::game::sim) fn adv_inventory_changed(&mut self, id: i32, mask: u64) {
        let trig = self.cmd.adv.trig.clone();
        if trig.get(kind::INVENTORY_CHANGED).is_empty() {
            return;
        }
        for slot in 0..crate::game::inventory::CRAFT {
            if mask & (1u64 << slot) == 0 {
                continue;
            }
            let Some(p) = self.players.get(&id) else { return };
            let changed = p.inv.slots[slot].clone();
            let (mut full, mut empty, mut occupied) = (0, 0, 0);
            for s in &p.inv.slots[..crate::game::inventory::CRAFT] {
                if s.is_empty() {
                    empty += 1;
                } else {
                    occupied += 1;
                    if s.count as i32 >= s.max_stack() as i32 {
                        full += 1;
                    }
                }
            }
            let mut only: Vec<u32> = trig.inv_rest.clone();
            if !changed.is_empty() {
                if let Some(l) = trig.inv_by_item.get(&changed.id) {
                    only.extend_from_slice(l);
                }
            }
            if only.is_empty() {
                continue;
            }
            only.sort_unstable();
            self.fire(id, kind::INVENTORY_CHANGED, Some(&only), |s, e| {
                if let Some(F::Slots([o, f, em])) = e.crit.get("slots") {
                    if !(o.matches(occupied as f64) && f.matches(full as f64) && em.matches(empty as f64)) {
                        return false;
                    }
                }
                let items = e.crit.items("items");
                match items {
                    [] => true,
                    [one] => !changed.is_empty() && s.item_pred_matches(one, &changed),
                    _ => {
                        let Some(p) = s.players.get(&e.player) else { return false };
                        let mut left: Vec<&ItemPred> = items.iter().collect();
                        for st in &p.inv.slots[..crate::game::inventory::CRAFT] {
                            if left.is_empty() {
                                break;
                            }
                            if !st.is_empty() {
                                left.retain(|ip| !s.item_pred_matches(ip, st));
                            }
                        }
                        left.is_empty()
                    }
                }
            });
        }
    }

    /// `RecipeUnlockedTrigger` for the recipes the player learned since the last look
    /// (vanilla fires it from `ServerRecipeBook.addRecipes`, wherever the recipe came from).
    fn adv_new_recipes(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let known = &p.book.known;
        let Some(t) = self.cmd.adv.track(id) else { return };
        if known.len() == t.recipes.len() {
            return;
        }
        let mut new: Vec<u16> = known.iter().copied().filter(|k| !t.recipes.contains(k)).collect();
        new.sort_unstable();
        t.recipes = known.clone();
        let r = crate::game::recipe::recipes();
        let trig = self.cmd.adv.trig.clone();
        for k in new {
            let key = ns(&r.get(k).key);
            if let Some(only) = trig.recipe.get(&key) {
                self.fire(id, kind::RECIPE_UNLOCKED, Some(only), |_, e| e.crit.holders("recipes").is_some_and(|h| h.has(&key)));
            }
        }
    }

    /// `RecipeCraftedTrigger` (recipe_crafted, crafter_recipe_crafted): the recipe and the
    /// stacks it used.
    pub(in crate::game::sim) fn adv_recipe_crafted(&mut self, id: i32, t: usize, recipe: &str, used: &[ItemStack]) {
        let key = ns(recipe);
        self.fire(id, t, None, |s, e| {
            if !e.crit.holders("recipes").is_some_and(|h| h.has(&key)) {
                return false;
            }
            // Each ingredient predicate takes one of the used stacks (empty slots too).
            let mut left: Vec<&ItemStack> = used.iter().collect();
            e.crit.items("ingredients").iter().all(|ip| match left.iter().position(|st| s.item_pred_matches(ip, st)) {
                Some(i) => {
                    left.remove(i);
                    true
                }
                None => false,
            })
        });
    }

    // ---------- items ----------

    /// Triggers about one item: consume_item, filled_bucket, used_totem, using_item,
    /// shot_crossbow.
    pub(in crate::game::sim) fn adv_item(&mut self, id: i32, t: usize, stack: &ItemStack) {
        self.fire(id, t, None, |s, e| s.adv_item_ok(e.crit.item("item"), stack));
    }

    /// `EnchantedItemTrigger`: the enchanted stack and the levels spent.
    pub(in crate::game::sim) fn adv_enchanted(&mut self, id: i32, stack: &ItemStack, levels: i32) {
        self.fire(id, kind::ENCHANTED_ITEM, None, |s, e| s.adv_item_ok(e.crit.item("item"), stack) && e.crit.bounds("levels").matches(levels as f64));
    }

    /// `ItemDurabilityTrigger` (`ItemStack.applyDamage`): `stack` as it was and its new
    /// damage; durability is what is left after, delta the old damage minus the new.
    fn adv_durability(&mut self, id: i32, stack: &ItemStack, new_damage: u16) {
        let left = stack.max_damage() as i32 - new_damage as i32;
        let delta = stack.damage() as i32 - new_damage as i32;
        self.fire(id, kind::ITEM_DURABILITY_CHANGED, None, |s, e| {
            s.adv_item_ok(e.crit.item("item"), stack) && e.crit.bounds("durability").matches(left as f64) && e.crit.bounds("delta").matches(delta as f64)
        });
    }

    /// `BrewedPotionTrigger`: a potion taken out of a brewing stand.
    pub(in crate::game::sim) fn adv_brewed(&mut self, id: i32, potion: Option<&str>) {
        self.fire(id, kind::BREWED_POTION, None, |_, e| match e.crit.holders("potion") {
            None => true,
            Some(h) => potion.is_some_and(|p| h.has(&ns(p))),
        });
    }

    /// `ConstructBeaconTrigger`: a beacon's level after it was built or rebuilt.
    pub(in crate::game::sim) fn adv_beacon(&mut self, id: i32, level: i32) {
        self.fire(id, kind::CONSTRUCT_BEACON, None, |_, e| e.crit.bounds("level").matches(level as f64));
    }

    /// `UsedEnderEyeTrigger`: how far the stronghold is.
    pub(in crate::game::sim) fn adv_ender_eye(&mut self, id: i32, at: [f64; 3]) {
        self.fire(id, kind::USED_ENDER_EYE, None, |_, e| {
            let (dx, dz) = (e.pos[0] - at[0], e.pos[2] - at[2]);
            e.crit.bounds("distance").matches_sqr(dx * dx + dz * dz)
        });
    }

    /// `LootTableTrigger`: the player opened a container that rolled this loot table.
    pub(in crate::game::sim) fn adv_container_loot(&mut self, id: i32, table: &str) {
        let key = ns(table);
        self.fire(id, kind::PLAYER_GENERATES_CONTAINER_LOOT, None, |_, e| e.crit.holders("loot_tables").is_some_and(|h| h.has(&key)));
    }

    // ---------- blocks ----------

    /// `ItemUsedOnLocationTrigger` (placed_block, item_used_on_block, any_block_use,
    /// default_block_use, allay_drop_item_on_block): the location condition sees the block
    /// (its center is the origin), the player and the item.
    pub(in crate::game::sim) fn adv_block_used(&mut self, id: i32, t: usize, pos: [i32; 3], tool: &ItemStack) {
        let state = self.world.get_block(pos[0], pos[1], pos[2]);
        self.fire(id, t, None, |s, e| match e.crit.cond("location") {
            None => true,
            Some(c) => {
                let ctx = LootCtx {
                    this: Some(e.player),
                    origin: Some([pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5]),
                    block: Some((state, pos)),
                    tool: Some(tool.clone()),
                    ..Default::default()
                };
                s.test_cond(c, &ctx, 0)
            }
        });
    }

    /// `ServerPlayerGameMode.useItemOn`: what the hand holds did something to the clicked
    /// block.
    pub(in crate::game::sim) fn adv_used_on_block(&mut self, id: i32, pos: [i32; 3], stack: &ItemStack) {
        self.block_answered = true;
        self.adv_block_used(id, kind::ITEM_USED_ON_BLOCK, pos, stack);
    }

    /// The same for a block that answers whatever the hand holds (doors, buttons, chests).
    /// (Vanilla's trigger gives the condition no item: nothing matches one.)
    pub(in crate::game::sim) fn adv_block_answers(&mut self, id: i32, pos: [i32; 3]) {
        self.block_answered = true;
        self.adv_block_used(id, kind::DEFAULT_BLOCK_USE, pos, &ItemStack::EMPTY);
    }

    /// `EnterBlockTrigger` for each block the player is inside (`onInsideBlock`; air is
    /// skipped), while some enter_block criterion listens.
    fn adv_enter_blocks(&mut self, id: i32) {
        if !self.adv_wants(id, kind::ENTER_BLOCK) {
            return;
        }
        let Some(p) = self.players.get(&id) else { return };
        if p.dead || p.gamemode == 3 {
            return;
        }
        let (x, y, z) = (p.snap.pos.x, p.snap.pos.y, p.snap.pos.z);
        let (w, h) = (0.3 - 1.0e-5, p.height() - 1.0e-5);
        let mut states = Vec::new();
        for bx in (x - w).floor() as i32..=(x + w).floor() as i32 {
            for by in (y + 1.0e-5).floor() as i32..=(y + h).floor() as i32 {
                for bz in (z - w).floor() as i32..=(z + w).floor() as i32 {
                    let s = self.world.get_block(bx, by, bz);
                    if !crate::data::behavior::air(s) {
                        states.push(s);
                    }
                }
            }
        }
        for state in states {
            self.adv_entered_block(id, state);
        }
    }

    /// `EnterBlockTrigger` for one block the player (or their ender pearl) is inside.
    pub(in crate::game::sim) fn adv_entered_block(&mut self, id: i32, state: u16) {
        let name = crate::data::blocks::registry().block_of(state).name;
        self.fire(id, kind::ENTER_BLOCK, None, |_, e| e.crit.holders("blocks").is_none_or(|b| b.has(name)) && state_matches(state, e.crit.state()));
    }

    /// `HoneyBlock.entityInside` as vanilla's server sees a player: it runs `travel` for
    /// players too, so its own `deltaMovement.y` gains gravity while the client says the
    /// player is in the air (the next move puts the player back where the client is). A
    /// honey block beside a player falling that fast slows that fall to a slide, and every
    /// 20 game ticks the slide fires slide_down_block.
    fn adv_honey_slide(&mut self, id: i32) {
        if !self.adv_wants(id, kind::SLIDE_DOWN_BLOCK) {
            return;
        }
        let Some(p) = self.players.get(&id) else { return };
        let held = p.dead || p.gamemode == 3 || p.flying || p.fall_flying || p.env.in_water || p.vehicle.is_some();
        let (x, y, z, ground) = (p.snap.pos.x, p.snap.pos.y, p.snap.pos.z, p.snap.pos.on_ground);
        let height = p.height();
        let slow = p.effects.iter().any(|e| e.id == crate::game::effect::SLOW_FALLING);
        let levitation = p.effects.iter().find(|e| e.id == crate::game::effect::LEVITATION).map(|e| e.amplifier as f64);
        let Some(t) = self.cmd.adv.track(id) else { return };
        if held {
            t.fall_dy = 0.0;
            return;
        }
        // `travelInAir`: the move (the ground stops it), then gravity and drag.
        let moved = if ground && t.fall_dy < 0.0 { 0.0 } else { t.fall_dy };
        let mut dy = match levitation {
            Some(a) => moved + (0.05 * (a + 1.0) - moved) * 0.2,
            None => moved - if slow && moved <= 0.0 { 0.01 } else { 0.08 },
        };
        dy *= 0.98f32 as f64;
        t.fall_dy = dy;
        if ground {
            return;
        }
        let y = y + moved;
        let honey = crate::data::blocks::registry().block("honey_block").map(|b| b.default);
        let Some(honey) = honey else { return };
        // `getOldDeltaY(dy) < -0.08`.
        let old = |dy: f64| dy / 0.98f32 as f64 + 0.08;
        let w = 0.3 - 1.0e-5;
        for bx in (x - w).floor() as i32..=(x + w).floor() as i32 {
            for by in (y + 1.0e-5).floor() as i32..=(y + height - 1.0e-5).floor() as i32 {
                for bz in (z - w).floor() as i32..=(z + w).floor() as i32 {
                    if self.world.get_block(bx, by, bz) != honey || y > by as f64 + 0.9375 - 1.0e-7 || old(dy) >= -0.08 {
                        continue;
                    }
                    let edge = 0.4375 + 0.3;
                    if (bx as f64 + 0.5 - x).abs() + 1.0e-7 <= edge && (bz as f64 + 0.5 - z).abs() + 1.0e-7 <= edge {
                        continue;
                    }
                    // `doSlideMovement`.
                    dy = (-0.05 - 0.08) * 0.98f32 as f64;
                    if let Some(t) = self.cmd.adv.track(id) {
                        t.fall_dy = dy;
                    }
                    if self.game_time() % 20 == 0 {
                        self.adv_slide_down(id, honey);
                    }
                }
            }
        }
    }

    /// `SlideDownBlockTrigger`: sliding down a honey block.
    pub(in crate::game::sim) fn adv_slide_down(&mut self, id: i32, state: u16) {
        let name = crate::data::blocks::registry().block_of(state).name;
        self.fire(id, kind::SLIDE_DOWN_BLOCK, None, |_, e| e.crit.holders("blocks").is_none_or(|b| b.has(name)) && state_matches(state, e.crit.state()));
    }

    /// `BeeNestDestroyedTrigger`: a nest or hive broken with this tool, holding bees.
    pub(in crate::game::sim) fn adv_bee_nest(&mut self, id: i32, state: u16, tool: &ItemStack, bees: i32) {
        let name = crate::data::blocks::registry().block_of(state).name;
        self.fire(id, kind::BEE_NEST_DESTROYED, None, |s, e| {
            e.crit.holders("blocks").is_none_or(|b| b.has(name)) && state_matches(state, e.crit.state()) && s.adv_item_ok(e.crit.item("item"), tool) && e.crit.bounds("num_bees_inside").matches(bees as f64)
        });
    }

    /// `TargetBlockTrigger` for a projectile that is out of the mob list while it flies:
    /// fired once it is back.
    pub(in crate::game::sim) fn adv_target_hit_later(&mut self, id: i32, projectile: i32, signal: i32) {
        if self.adv_wants(id, kind::TARGET_HIT) {
            self.cmd.adv.later.push(Later::TargetHit { id, projectile, signal });
        }
    }

    /// `TargetBlockTrigger`: a projectile hit a target block.
    fn adv_target_hit(&mut self, id: i32, projectile: i32, signal: i32) {
        self.fire(id, kind::TARGET_HIT, None, |s, e| e.crit.bounds("signal_strength").matches(signal as f64) && s.adv_entity_ok(e.crit.cond("projectile"), e.pos, Some(projectile)));
    }

    // ---------- entities ----------

    /// Triggers about one entity: summoned_entity, tame_animal.
    pub(in crate::game::sim) fn adv_entity(&mut self, id: i32, t: usize, entity: i32) {
        self.fire(id, t, None, |s, e| s.adv_entity_ok(e.crit.cond("entity"), e.pos, Some(entity)));
    }

    /// Item and entity: player_interacted_with_entity, player_sheared_equipment,
    /// thrown_item_picked_up_by_entity, thrown_item_picked_up_by_player.
    pub(in crate::game::sim) fn adv_item_entity(&mut self, id: i32, t: usize, stack: &ItemStack, entity: Option<i32>) {
        self.fire(id, t, None, |s, e| s.adv_item_ok(e.crit.item("item"), stack) && s.adv_entity_ok(e.crit.cond("entity"), e.pos, entity));
    }

    /// `KilledTrigger` (player_killed_entity, entity_killed_player,
    /// kill_mob_near_sculk_catalyst): the other entity and the killing blow.
    pub(in crate::game::sim) fn adv_killed(&mut self, id: i32, t: usize, other: Option<i32>, blow: &crate::game::mob::Damage) {
        self.fire(id, t, None, |s, e| {
            s.adv_entity_ok(e.crit.cond("entity"), e.pos, other)
                && match e.crit.get("killing_blow") {
                    Some(F::Source(p)) => s.damage_source_matches(p, e.pos, blow, 0),
                    _ => true,
                }
        });
    }

    /// A player died (`ServerPlayer.die`): `killer.awardKillScore` fires entity_killed_player
    /// for the victim and, for a killing player, player_killed_entity.
    pub(in crate::game::sim) fn adv_player_died(&mut self, id: i32, credit: Option<i32>, kind: crate::game::DamageKind, attacker: Option<i32>) {
        let Some(killer) = credit.filter(|k| *k != id) else { return };
        let blow = crate::game::mob::Damage { kind, attacker, direct: attacker.filter(|_| !kind.is_projectile()), pos: None, breach: 0 };
        self.adv_killed(id, kind::ENTITY_KILLED_PLAYER, Some(killer), &blow);
        if self.players.contains_key(&killer) {
            self.adv_killed(killer, kind::PLAYER_KILLED_ENTITY, Some(id), &blow);
        }
    }

    /// The blow that killed a mob and the player who gets the kill (vanilla
    /// `getLastDamageSource`, else a player attack by `getLastHurtByPlayer`).
    fn mob_kill_blow(&self, id: i32) -> Option<(i32, crate::game::mob::Damage)> {
        let m = self.mobs.list.get(&id)?;
        let (killer, _) = m.last_hurt_by_player?;
        let blow = m.last_damage.unwrap_or(crate::game::mob::Damage::by(crate::game::DamageKind::PlayerAttack, killer));
        Some((killer, blow))
    }

    /// A mob died with a player's kill credit: player_killed_entity.
    pub(in crate::game::sim) fn adv_mob_died(&mut self, id: i32) {
        if let Some((killer, blow)) = self.mob_kill_blow(id).filter(|(k, _)| *k != id) {
            self.adv_killed(killer, kind::PLAYER_KILLED_ENTITY, Some(id), &blow);
        }
    }

    /// A sculk catalyst took a dying mob's experience (`tryAwardItSpreadsAdvancement`).
    pub(in crate::game::sim) fn adv_catalyst_kill(&mut self, id: i32) {
        if let Some((killer, blow)) = self.mob_kill_blow(id) {
            self.adv_killed(killer, kind::KILL_MOB_NEAR_SCULK_CATALYST, Some(id), &blow);
        }
    }

    /// Breeding done in the mob step: the baby joins the world after it, so the trigger
    /// waits for the end of the tick (vanilla tests the baby before adding it).
    pub(in crate::game::sim) fn adv_bred_later(&mut self, id: i32, parent: i32, partner: i32, child: Option<i32>) {
        self.cmd.adv.later.push(Later::Bred { id, parent, partner, child });
    }

    /// Fire the triggers that waited for the end of the tick (or for a flying projectile
    /// to be back in the mob list).
    pub(in crate::game::sim) fn adv_fire_later(&mut self) {
        for l in std::mem::take(&mut self.cmd.adv.later) {
            match l {
                Later::Bred { id, parent, partner, child } => self.adv_bred(id, parent, partner, child),
                Later::TargetHit { id, projectile, signal } => self.adv_target_hit(id, projectile, signal),
                Later::Lightning { id, bolt, bystanders } => self.adv_lightning(id, bolt, &bystanders),
                Later::Explosion { id, at, cause } => self.adv_explosion_hit(id, at, Some(cause)),
            }
        }
    }

    /// A right click on a mob that it took: tame_animal when the click made the player its
    /// owner (`TamableAnimal.tame`), then player_interacted_with_entity (`handleInteract`).
    pub(in crate::game::sim) fn adv_interacted(&mut self, id: i32, target: i32, owner_before: Option<uuid::Uuid>, player: uuid::Uuid, item: &ItemStack) {
        if owner_before.is_none() && self.mobs.list.get(&target).and_then(|m| m.owner) == Some(player) {
            self.adv_entity(id, kind::TAME_ANIMAL, target);
            self.plugin_tame(id, target);
        }
        self.adv_item_entity(id, kind::PLAYER_INTERACTED_WITH_ENTITY, item, Some(target));
    }

    /// `BredAnimalsTrigger`: the two parents and the baby (none for a lone parent).
    pub(in crate::game::sim) fn adv_bred(&mut self, id: i32, parent: i32, partner: i32, child: Option<i32>) {
        self.fire(id, kind::BRED_ANIMALS, None, |s, e| {
            s.adv_entity_ok(e.crit.cond("parent"), e.pos, Some(parent)) && s.adv_entity_ok(e.crit.cond("partner"), e.pos, Some(partner)) && s.adv_entity_ok(e.crit.cond("child"), e.pos, child)
        });
    }

    /// The player (in this level) who started curing zombie villager `from`, when it is
    /// turning into villager `to` (`ZombieVillager.finishConversion`).
    pub(in crate::game::sim) fn adv_curer(&self, from: i32, to: &crate::game::mob::Mob) -> Option<i32> {
        use crate::game::mob::types_gen::id as ty;
        let m = self.mobs.list.get(&from).filter(|m| m.ty == ty::ZOMBIE_VILLAGER && to.ty == ty::VILLAGER)?;
        let mut c = crate::nbt::Compound::new();
        crate::game::mob::kinds::zombie_villager::save(m, &mut c);
        let u = c.get("ConversionPlayer").and_then(crate::game::mob::save::uuid_of)?;
        self.players.values().find(|p| p.snap.uuid == u).map(|p| p.snap.id)
    }

    /// `CuredZombieVillagerTrigger`.
    pub(in crate::game::sim) fn adv_cured(&mut self, id: i32, zombie: i32, villager: i32) {
        self.fire(id, kind::CURED_ZOMBIE_VILLAGER, None, |s, e| s.adv_entity_ok(e.crit.cond("zombie"), e.pos, Some(zombie)) && s.adv_entity_ok(e.crit.cond("villager"), e.pos, Some(villager)));
    }

    /// `TradeTrigger`: the trader and what the player got.
    pub(in crate::game::sim) fn adv_trade(&mut self, id: i32, villager: i32, stack: &ItemStack) {
        self.fire(id, kind::VILLAGER_TRADE, None, |s, e| s.adv_entity_ok(e.crit.cond("villager"), e.pos, Some(villager)) && s.adv_item_ok(e.crit.item("item"), stack));
    }

    /// `FishingRodHookedTrigger`: the rod, what the hook caught (an entity, or the bobber
    /// for items) and the items reeled in.
    pub(in crate::game::sim) fn adv_fishing(&mut self, id: i32, rod: &ItemStack, entity: Option<i32>, items: &[ItemStack]) {
        self.fire(id, kind::FISHING_ROD_HOOKED, None, |s, e| {
            if !s.adv_item_ok(e.crit.item("rod"), rod) || !s.adv_entity_ok(e.crit.cond("entity"), e.pos, entity) {
                return false;
            }
            match e.crit.item("item") {
                None => true,
                Some(ip) => {
                    let on_line = entity.and_then(|x| s.entities.get(&x)).and_then(|w| match &w.body {
                        crate::game::sim::Body::Item { stack, .. } => Some(stack),
                        _ => None,
                    });
                    on_line.is_some_and(|st| s.item_pred_matches(ip, st)) || items.iter().any(|st| s.item_pred_matches(ip, st))
                }
            }
        });
    }

    /// `PlayerHurtEntityTrigger` / `EntityHurtPlayerTrigger`: the damage before and after
    /// armor and the like, whether a shield took it, and the other entity.
    pub(in crate::game::sim) fn adv_hurt(&mut self, id: i32, t: usize, dmg: &crate::game::mob::Damage, dealt: f32, taken: f32, blocked: bool, entity: Option<i32>) {
        self.fire(id, t, None, |s, e| {
            let ok = match e.crit.get("damage") {
                Some(F::Damage(p)) => {
                    p.dealt.matches(dealt as f64)
                        && p.taken.matches(taken as f64)
                        && p.source.as_ref().is_none_or(|sp| dmg.attacker.is_some_and(|a| s.entity_matches(sp, Some(e.pos), a, 0)))
                        && p.blocked.is_none_or(|b| b == blocked)
                        && p.ty.as_ref().is_none_or(|ty| s.damage_source_matches(ty, e.pos, dmg, 0))
                }
                _ => true,
            };
            ok && (t != kind::PLAYER_HURT_ENTITY || s.adv_entity_ok(e.crit.cond("entity"), e.pos, entity))
        });
    }

    /// The end of `LivingEntity.hurtServer` for a player: entity_hurt_player, and
    /// player_hurt_entity for a player who did it. `dealt`: the damage before the shield,
    /// `taken`: after it (armor comes later).
    pub(in crate::game::sim) fn adv_player_hurt(&mut self, id: i32, dmg: &crate::game::mob::Damage, dealt: f32, taken: f32, blocked: bool) {
        self.adv_hurt(id, kind::ENTITY_HURT_PLAYER, dmg, dealt, taken, blocked, None);
        if let Some(a) = dmg.attacker.filter(|a| self.players.contains_key(a)) {
            self.adv_hurt(a, kind::PLAYER_HURT_ENTITY, dmg, dealt, taken, blocked, Some(id));
        }
    }

    /// A mob took damage: player_hurt_entity for a player who caused it.
    pub(in crate::game::sim) fn adv_mob_hurt(&mut self, victim: i32, dmg: &crate::game::mob::Damage, amount: f32) {
        if let Some(a) = dmg.attacker.filter(|a| self.players.contains_key(a)) {
            self.adv_hurt(a, kind::PLAYER_HURT_ENTITY, dmg, amount, amount, false, Some(victim));
        }
    }

    /// `EffectsChangedTrigger`: the player's effects now, and the entity that gave one.
    pub(in crate::game::sim) fn adv_effects_changed(&mut self, id: i32, source: Option<i32>) {
        self.fire(id, kind::EFFECTS_CHANGED, None, |s, e| {
            let ok = match e.crit.get("effects") {
                Some(F::Effects(list)) => {
                    let mut pr = pred::EntityPred::default();
                    pr.parts.push(pred::EPart::Effects(list.clone()));
                    s.entity_matches(&pr, Some(e.pos), e.player, 0)
                }
                _ => true,
            };
            ok && s.adv_entity_ok(e.crit.cond("source"), e.pos, source)
        });
    }

    /// `LightningStrikeTrigger` for a bolt that is out of the mob list: fired once it is back.
    pub(in crate::game::sim) fn adv_lightning_queue(&mut self, id: i32, bolt: i32, bystanders: Vec<i32>) {
        self.cmd.adv.later.push(Later::Lightning { id, bolt, bystanders });
    }

    /// `LightningStrikeTrigger`: the bolt, and the living entities near it that it did not
    /// strike (the player too, when near).
    fn adv_lightning(&mut self, id: i32, bolt: i32, bystanders: &[i32]) {
        self.fire(id, kind::LIGHTNING_STRIKE, None, |s, e| {
            s.adv_entity_ok(e.crit.cond("lightning"), e.pos, Some(bolt)) && (e.crit.cond("bystander").is_none() || bystanders.iter().any(|b| s.adv_entity_ok(e.crit.cond("bystander"), e.pos, Some(*b))))
        });
    }

    /// `ChanneledLightningTrigger`: each victim condition matches one of the entities struck.
    pub(in crate::game::sim) fn adv_channeled(&mut self, id: i32, victims: &[i32]) {
        self.fire(id, kind::CHANNELED_LIGHTNING, None, |s, e| e.crit.conds("victims").iter().all(|c| victims.iter().any(|v| s.adv_entity_ok(Some(c), e.pos, Some(*v)))));
    }

    /// The end of `AbstractArrow.onHitEntity` after the arrow hurt living `target`: a
    /// piercing arrow keeps the entities it killed and fires with all of them at each hit;
    /// another fires when its target died.
    pub(in crate::game::sim) fn adv_arrow_hit(&mut self, arrow: &mut crate::game::mob::Mob, owner: Option<i32>, target: i32, piercing: bool) {
        let (alive, ty) = if let Some(p) = self.players.get(&target) {
            (!p.dead, "minecraft:player")
        } else if let Some(m) = self.mobs.list.get(&target).filter(|m| m.t.has(crate::game::mob::types::MobType::LIVING)) {
            (m.alive(), super::select::mob_type_id(m.ty))
        } else {
            return;
        };
        let Some(p) = crate::game::mob::projectile::proj_mut(arrow) else { return };
        if piercing {
            let list = p.pierced_killed.get_or_insert_with(Vec::new);
            if !alive {
                list.push((target, ty.to_string()));
            }
        }
        let Some(id) = owner else { return };
        let weapon = p.weapon.clone();
        let victims = match &p.pierced_killed {
            Some(l) => l.clone(),
            None if !alive => vec![(target, ty.to_string())],
            None => return,
        };
        self.adv_killed_by_arrow(id, &victims, weapon.as_ref());
    }

    /// `KilledByArrowTrigger`: what one shot killed (each victim condition takes a
    /// different victim), how many entity types, the weapon.
    pub(in crate::game::sim) fn adv_killed_by_arrow(&mut self, id: i32, victims: &[(i32, String)], weapon: Option<&ItemStack>) {
        let types: std::collections::BTreeSet<&str> = victims.iter().map(|v| v.1.as_str()).collect();
        self.fire(id, kind::KILLED_BY_ARROW, None, |s, e| {
            let mut left: Vec<i32> = victims.iter().map(|v| v.0).collect();
            let all = e.crit.conds("victims").iter().all(|c| match left.iter().position(|v| s.adv_entity_ok(Some(c), e.pos, Some(*v))) {
                Some(i) => {
                    left.remove(i);
                    true
                }
                None => false,
            });
            all && e.crit.bounds("unique_entity_types").matches(types.len() as f64) && e.crit.item("fired_from_weapon").is_none_or(|ip| weapon.is_some_and(|w| s.item_pred_matches(ip, w)))
        });
    }

    /// `SpearMobsTrigger`: how many mobs one spear charge hit.
    pub(in crate::game::sim) fn adv_spear_mobs(&mut self, id: i32, count: i32) {
        self.fire(id, kind::SPEAR_MOBS, None, |_, e| e.crit.int("count").is_none_or(|c| c == count));
    }

    // ---------- movement ----------

    /// `ChangeDimensionTrigger` and, back from the Nether, `nether_travel` (`DistanceTrigger`
    /// from where the player entered the Nether).
    /// `before`: where the player stood before the trip.
    pub(in crate::game::sim) fn adv_changed_dimension(&mut self, id: i32, from: Dim, to: Dim, before: [f64; 3]) {
        let (fk, tk) = (from.key(), to.key());
        self.fire(id, kind::CHANGED_DIMENSION, None, |_, e| e.crit.id("from").is_none_or(|f| f == fk) && e.crit.id("to").is_none_or(|t| t == tk));
        let Some(t) = self.cmd.adv.track(id) else { return };
        let entered = t.nether_entry;
        if from == Dim::Overworld && to == Dim::Nether {
            t.nether_entry = Some(before);
        } else if to != Dim::Nether {
            t.nether_entry = None;
        }
        if from == Dim::Nether && to == Dim::Overworld {
            if let Some(start) = entered {
                self.adv_distance(id, kind::NETHER_TRAVEL, start);
            }
        }
    }

    /// `DistanceTrigger` (nether_travel, fall_from_height, ride_entity_in_lava): where the
    /// trip started (tested against `start_position`) and how far the player is from it.
    pub(in crate::game::sim) fn adv_distance(&mut self, id: i32, t: usize, start: [f64; 3]) {
        self.fire(id, t, None, |s, e| {
            e.crit.location("start_position").is_none_or(|l| s.location_matches(l, start)) && e.crit.distance().is_none_or(|d| super::predicate::distance_matches(d, start, e.pos))
        });
    }

    /// `ServerPlayer.onExplosionHit`: remember where the blast found the player for the
    /// next fall. A cause out of the mob list (a wind charge as it bursts) is tested once
    /// it is back.
    pub(in crate::game::sim) fn adv_explosion_later(&mut self, id: i32, cause: Option<i32>) {
        if !self.adv_wants(id, kind::FALL_AFTER_EXPLOSION) {
            return;
        }
        let Some(at) = self.players.get(&id).map(|p| [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z]) else { return };
        match cause {
            Some(c) if self.ent(c).is_none() => self.cmd.adv.later.push(Later::Explosion { id, at, cause: c }),
            _ => self.adv_explosion_hit(id, at, cause),
        }
    }

    fn adv_explosion_hit(&mut self, id: i32, at: [f64; 3], cause: Option<i32>) {
        let trig = self.cmd.adv.trig.clone();
        let causes = match cause {
            None => Vec::new(),
            Some(_) => self.in_ent_level(id, |s| {
                let pos = s.players.get(&id).map_or(at, |p| [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z]);
                let list = trig.get(kind::FALL_AFTER_EXPLOSION);
                (0..list.len()).filter(|&i| list[i].cond("cause").is_some_and(|c| s.adv_entity_ok(Some(c), pos, cause))).collect()
            }),
        };
        if let Some(t) = self.cmd.adv.track(id) {
            t.explosion = Some(Impact { at, trig, causes });
        }
    }

    /// `FallAfterExplosionTrigger`: a fall that starts at or above where a blast hit.
    fn adv_fall_after_explosion(&mut self, id: i32, b: &Impact) {
        let same = Arc::ptr_eq(&b.trig, &self.cmd.adv.trig);
        let list = b.trig.get(kind::FALL_AFTER_EXPLOSION);
        self.fire(id, kind::FALL_AFTER_EXPLOSION, None, |s, e| {
            e.crit.location("start_position").is_none_or(|l| s.location_matches(l, b.at))
                && e.crit.distance().is_none_or(|d| super::predicate::distance_matches(d, b.at, e.pos))
                && (e.crit.cond("cause").is_none() || same && list.iter().position(|c| std::ptr::eq(c, e.crit)).is_some_and(|i| b.causes.contains(&i)))
        });
    }

    /// `LevitationTrigger`: distance from where levitation started and for how long.
    pub(in crate::game::sim) fn adv_levitation(&mut self, id: i32, start: [f64; 3], ticks: i32) {
        self.fire(id, kind::LEVITATION, None, |_, e| e.crit.distance().is_none_or(|d| super::predicate::distance_matches(d, start, e.pos)) && e.crit.bounds("duration").matches(ticks as f64));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::sim::environment_tests::join;
    use crate::game::sim::redstone_tests::sim;

    fn done(s: &Sim, id: i32, adv: &str) -> bool {
        let i = s.cmd.adv.tree.get(adv).unwrap_or_else(|| panic!("no advancement {adv}"));
        s.cmd.adv.is_done(id, i)
    }

    fn stack(name: &str) -> ItemStack {
        ItemStack::new(crate::data::items::item_id(name).unwrap(), 1)
    }

    /// Every criterion of vanilla's advancements can be read.
    #[test]
    fn vanilla_criteria_all_parse() {
        let mut bad = Vec::new();
        for path in crate::data::items::datapack_list("advancement/") {
            let file = crate::data::items::datapack_json(path).unwrap();
            for (name, c) in file["criteria"].as_object().unwrap() {
                let trigger = c.get("trigger").and_then(|t| t.as_str()).unwrap_or_default();
                let short = trigger.strip_prefix("minecraft:").unwrap_or(trigger);
                if short == "impossible" {
                    continue;
                }
                if let Err(e) = parse_crit(0, short, c.get("conditions")) {
                    bad.push(format!("{path} {name}: {e}"));
                }
            }
        }
        assert!(bad.is_empty(), "{} criteria fail: {:#?}", bad.len(), &bad[..bad.len().min(20)]);
        let (tree, t) = super::super::advcmd::load_tree_for_tests();
        // Each knows its own number.
        for c in t.by.iter().flatten() {
            assert_eq!(c.number, tree.list[c.adv].first + c.place as u32);
            assert_eq!(tree.owner(c.number), c.adv);
        }
        // Recipe advancements name their item; only a few inventory criteria scan everything.
        assert!(t.inv_rest.len() < 40, "{} inventory criteria are tested on every change", t.inv_rest.len());
        assert!(!t.recipe.is_empty());
    }

    /// Items, kills, damage and dimension changes earn vanilla's advancements.
    #[test]
    fn game_events_earn_vanilla_advancements() {
        use crate::game::DamageKind;
        let mut s = sim("adv-triggers");
        let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        s.adv_join(p);
        // Stone Age: cobblestone in the inventory (inventory_changed with an item tag).
        assert!(!done(&s, p, "minecraft:story/mine_stone"));
        s.players.get_mut(&p).unwrap().inv.add(stack("cobblestone"));
        s.flush();
        assert!(done(&s, p, "minecraft:story/mine_stone"));
        // The recipe advancement for stone bricks wants stone, not cobblestone.
        assert!(!done(&s, p, "minecraft:recipes/building_blocks/stone_bricks"));
        // Monster Hunter: a zombie the player killed (player_killed_entity, entity type).
        let z = s.spawn_mob(crate::game::mob::types_gen::id::ZOMBIE, [3.5, -60.0, 0.5], crate::game::mob::SpawnReason::Command, None);
        let pig = s.spawn_mob(crate::game::mob::types_gen::id::PIG, [0.5, -60.0, 3.5], crate::game::mob::SpawnReason::Command, None);
        let uuid = s.players[&p].snap.uuid;
        s.mobs.list.get_mut(&pig).unwrap().last_hurt_by_player = Some((p, uuid));
        s.entity_died(pig, [0.5, -60.0, 3.5], 0, false);
        assert!(!done(&s, p, "minecraft:adventure/kill_a_mob"), "pigs are not monsters");
        s.mobs.list.get_mut(&z).unwrap().last_hurt_by_player = Some((p, uuid));
        s.entity_died(z, [3.5, -60.0, 0.5], 0, false);
        assert!(done(&s, p, "minecraft:adventure/kill_a_mob"));
        // A skeleton killed up close with a sword is no Sniper Duel (distance and the
        // projectile damage tag).
        let sk = s.spawn_mob(crate::game::mob::types_gen::id::SKELETON, [2.5, -60.0, 0.5], crate::game::mob::SpawnReason::Command, None);
        s.mobs.list.get_mut(&sk).unwrap().last_hurt_by_player = Some((p, uuid));
        s.entity_died(sk, [2.5, -60.0, 0.5], 0, false);
        assert!(!done(&s, p, "minecraft:adventure/sniper_duel"));
        let sk = s.spawn_mob(crate::game::mob::types_gen::id::SKELETON, [60.5, -60.0, 0.5], crate::game::mob::SpawnReason::Command, None);
        {
            let m = s.mobs.list.get_mut(&sk).unwrap();
            m.last_hurt_by_player = Some((p, uuid));
            m.last_damage = Some(crate::game::mob::Damage { kind: DamageKind::Arrow, attacker: Some(p), direct: None, pos: None, breach: 0 });
        }
        s.entity_died(sk, [60.5, -60.0, 0.5], 0, false);
        assert!(done(&s, p, "minecraft:adventure/sniper_duel"));
        // Eating: Husbandry's root (consume_item).
        assert!(!done(&s, p, "minecraft:husbandry/root"));
        s.adv_item(p, kind::CONSUME_ITEM, &stack("bread"));
        assert!(done(&s, p, "minecraft:husbandry/root"));
        // We Need to Go Deeper: the player is in the Nether at the next look.
        s.tick_advancements();
        assert!(!done(&s, p, "minecraft:story/enter_the_nether"));
        s.players.get_mut(&p).unwrap().snap.dim = Dim::Nether;
        s.tick_advancements();
        assert!(done(&s, p, "minecraft:story/enter_the_nether"));
        // Subspace Bubble: 7000 blocks in the overworld from where the player entered the
        // Nether (nether_travel).
        {
            let pl = s.players.get_mut(&p).unwrap();
            pl.snap.dim = Dim::Overworld;
            pl.snap.pos.x = 7100.0;
        }
        s.tick_advancements();
        assert!(done(&s, p, "minecraft:nether/fast_travel"));
    }

    /// Which of the triggers for clicks on blocks hear what (`ServerPlayerGameMode.useItemOn`
    /// and `handleUseItemOn`).
    #[test]
    fn clicks_on_blocks() {
        use crate::game::sim::redstone_tests::st;
        let mut s = sim("adv-clicks");
        for t in ["any_block_use", "default_block_use", "item_used_on_block"] {
            let file = serde_json::json!({"criteria": {"a": {"trigger": t}}});
            s.cmd.fns.adv_files.insert(format!("test:{t}"), file.to_string().into_bytes());
        }
        let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        s.cmd.fns.generation += 1;
        s.adv_join(p);
        let mut heard = |s: &mut Sim, block: u16, held: &str| {
            s.set_block(2, -60, 2, block, false);
            let pl = s.players.get_mut(&p).unwrap();
            let slot = pl.inv.selected;
            pl.inv.set(slot, if held.is_empty() { ItemStack::EMPTY } else { stack(held) });
            s.use_item_on(p, 0, 2, -60, 2, 1, [0.5, 1.0, 0.5], false);
            ["any_block_use", "default_block_use", "item_used_on_block"].map(|t| {
                let name = format!("test:{t}");
                let was = done(s, p, &name);
                let i = s.cmd.adv.tree.get(&name).unwrap();
                s.revoke(p, i, 0);
                was
            })
        };
        let (any, bare, item) = (true, true, true);
        assert_eq!(heard(&mut s, st("stone", &[]), ""), [false; 3], "nothing happens");
        assert_eq!(heard(&mut s, st("lever", &[("face", "floor")]), ""), [any, bare, false]);
        assert_eq!(heard(&mut s, st("lever", &[("face", "floor")]), "stick"), [any, bare, false], "whatever is in the hand");
        assert_eq!(heard(&mut s, st("oak_door", &[]), ""), [any, bare, false]);
        assert_eq!(heard(&mut s, st("stone", &[]), "dirt"), [any, false, item], "a block is placed on it");
        assert_eq!(heard(&mut s, st("oak_log", &[]), "iron_axe"), [any, false, item]);
        // (Judged by what the block was before: "Wax On" asks for one that can be waxed.)
        assert_eq!(heard(&mut s, st("copper_block", &[]), "honeycomb"), [any, false, item]);
        assert!(done(&s, p, "minecraft:husbandry/wax_on"));
        assert_eq!(heard(&mut s, st("stone", &[]), "stick"), [false; 3]);
        assert_eq!(heard(&mut s, st("composter", &[]), "wheat_seeds"), [any, false, item]);
        assert_eq!(heard(&mut s, st("composter", &[("level", "8")]), "wheat_seeds"), [any, bare, false], "the bone meal comes out");
    }

    /// A shield that takes an arrow is Not Today, Thank You (entity_hurt_player, blocked);
    /// a fall from the top of the world to its bottom is Caves & Cliffs.
    #[test]
    fn blocking_and_falling() {
        let mut s = sim("adv-block-fall");
        let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        s.adv_join(p);
        let arrow = crate::game::mob::Damage { kind: crate::game::DamageKind::Arrow, attacker: None, direct: None, pos: None, breach: 0 };
        s.adv_player_hurt(p, &arrow, 5.0, 5.0, false);
        assert!(!done(&s, p, "minecraft:story/deflect_arrow"));
        s.adv_player_hurt(p, &arrow, 5.0, 0.0, true);
        assert!(done(&s, p, "minecraft:story/deflect_arrow"));
        s.tick_advancements();
        {
            let pl = s.players.get_mut(&p).unwrap();
            pl.snap.pos.y = 320.0;
            pl.fall_distance = 0.5;
        }
        s.tick_advancements();
        {
            let pl = s.players.get_mut(&p).unwrap();
            pl.snap.pos.y = -60.0;
            pl.fall_distance = 0.0;
        }
        s.tick_advancements();
        assert!(done(&s, p, "minecraft:adventure/fall_from_world_height"));
    }

    /// The hooks added for crossbows, piercing arrows, curing, bee nests, brewing, pots
    /// and lightning earn the vanilla advancements that use them.
    #[test]
    fn more_hooks_earn_vanilla_advancements() {
        use crate::game::mob::types_gen::id as ty;
        use crate::game::mob::{projectile as pj, SpawnReason};
        let mut s = sim("adv-more-hooks");
        let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        s.adv_join(p);
        let uuid = s.players[&p].snap.uuid;
        // Ol' Betsy: a crossbow shot (shot_crossbow).
        s.adv_item(p, kind::SHOT_CROSSBOW, &stack("bow"));
        assert!(!done(&s, p, "minecraft:adventure/ol_betsy"));
        s.adv_item(p, kind::SHOT_CROSSBOW, &stack("crossbow"));
        assert!(done(&s, p, "minecraft:adventure/ol_betsy"));
        // Two Birds, One Arrow: a piercing crossbow arrow kills two phantoms; the first
        // kill alone is not enough.
        let shooter = pj::Shooter { id: p, uuid, player: true, pos: [0.5, -60.0, 0.5], eye_height: 1.62, vel: [0.0; 3], on_ground: true, yaw: 0.0, pitch: 0.0 };
        let mut arrow = pj::from_shooter(ty::ARROW, &shooter, stack("arrow"), Some(stack("crossbow")));
        pj::set_pierce_level(&mut arrow, 1);
        let a = s.spawn_mob(ty::PHANTOM, [0.5, -55.0, 3.5], SpawnReason::Command, None);
        let b = s.spawn_mob(ty::PHANTOM, [0.5, -55.0, 5.5], SpawnReason::Command, None);
        s.mobs.list.get_mut(&a).unwrap().health = 0.0;
        s.adv_arrow_hit(&mut arrow, Some(p), a, true);
        assert!(!done(&s, p, "minecraft:adventure/two_birds_one_arrow"));
        s.mobs.list.get_mut(&b).unwrap().health = 0.0;
        s.adv_arrow_hit(&mut arrow, Some(p), b, true);
        assert!(done(&s, p, "minecraft:adventure/two_birds_one_arrow"));
        // Zombie Doctor: the player who fed the golden apple, when the villager takes over.
        let z = s.spawn_mob(ty::ZOMBIE_VILLAGER, [4.5, -60.0, 0.5], SpawnReason::Command, None);
        let mut c = crate::nbt::Compound::new();
        c.insert("ConversionPlayer", crate::game::mob::save::uuid_tag(uuid));
        c.insert("ConversionTime", crate::nbt::Tag::Int(10));
        crate::game::mob::kinds::zombie_villager::load(s.mobs.list.get_mut(&z).unwrap(), &c);
        let v = s.spawn_mob(ty::VILLAGER, [4.5, -60.0, 0.5], SpawnReason::Command, None);
        let curer = s.adv_curer(z, &s.mobs.list[&v]);
        assert_eq!(curer, Some(p));
        assert_eq!(s.adv_curer(v, &s.mobs.list[&v]), None, "only a zombie villager is cured");
        s.adv_cured(p, z, v);
        assert!(done(&s, p, "minecraft:story/cure_zombie_villager"));
        // Total Beelocation: a nest with three bees, broken with silk touch.
        let nest = crate::data::blocks::registry().block("bee_nest").unwrap().default;
        let mut silk = stack("diamond_pickaxe");
        let mut e = crate::nbt::Compound::new();
        e.insert("minecraft:silk_touch", crate::nbt::Tag::Int(1));
        silk.set_component("enchantments", crate::nbt::Tag::Compound(e));
        s.adv_bee_nest(p, nest, &stack("diamond_pickaxe"), 3);
        s.adv_bee_nest(p, nest, &silk, 2);
        assert!(!done(&s, p, "minecraft:husbandry/silk_touch_nest"));
        s.adv_bee_nest(p, nest, &silk, 3);
        assert!(done(&s, p, "minecraft:husbandry/silk_touch_nest"));
        // Local Brewery: any potion taken out of a brewing stand.
        s.adv_brewed(p, Some("minecraft:awkward"));
        assert!(done(&s, p, "minecraft:nether/brew_potion"));
        // Careful Restoration: a decorated pot made of four sherds, not of bricks.
        let sherd = stack("angler_pottery_sherd");
        s.adv_recipe_crafted(p, kind::RECIPE_CRAFTED, "minecraft:decorated_pot", &[stack("brick"), sherd.clone(), sherd.clone(), sherd.clone()]);
        assert!(!done(&s, p, "minecraft:adventure/craft_decorated_pot_using_only_sherds"));
        s.adv_recipe_crafted(p, kind::RECIPE_CRAFTED, "minecraft:decorated_pot", &[ItemStack::EMPTY, sherd.clone(), sherd.clone(), sherd.clone(), sherd]);
        assert!(done(&s, p, "minecraft:adventure/craft_decorated_pot_using_only_sherds"));
        // Surge Protector: a bolt that set nothing on fire, with a villager near it.
        let bolt = s.add_mob(crate::game::mob::lightning::lightning([8.5, -60.0, 0.5], None, false));
        s.mobs.list.get_mut(&bolt).unwrap().removed = true;
        s.adv_lightning_queue(p, bolt, vec![p]);
        s.adv_fire_later();
        assert!(!done(&s, p, "minecraft:adventure/lightning_rod_with_villager_no_fire"), "no villager near");
        crate::game::mob::lightning::bolt_mut(s.mobs.list.get_mut(&bolt).unwrap()).unwrap().blocks_set_on_fire = 1;
        s.adv_lightning_queue(p, bolt, vec![v]);
        s.adv_fire_later();
        assert!(!done(&s, p, "minecraft:adventure/lightning_rod_with_villager_no_fire"), "it set a fire");
        crate::game::mob::lightning::bolt_mut(s.mobs.list.get_mut(&bolt).unwrap()).unwrap().blocks_set_on_fire = 0;
        s.adv_lightning_queue(p, bolt, vec![v]);
        s.adv_fire_later();
        assert!(done(&s, p, "minecraft:adventure/lightning_rod_with_villager_no_fire"));
    }

    #[test]
    fn honey_block_slides() {
        const STICKY: &str = "minecraft:adventure/honey_block_slide";
        let mut s = sim("adv-honey");
        let (p, _rx) = join(&mut s, [2.75, -46.0, 0.5]);
        s.adv_join(p);
        let honey = crate::data::blocks::registry().block("honey_block").unwrap().default;
        for y in -60..-44 {
            s.set_block_flags([3, y, 0], honey, 3);
        }
        // The client slides down at its own pace; the server's fall gains gravity.
        let fall = |s: &mut Sim, x: f64, ticks: u32| {
            for i in 0..ticks {
                let pl = s.players.get_mut(&p).unwrap();
                (pl.snap.pos.x, pl.snap.pos.y, pl.snap.pos.on_ground) = (x, -46.0 - 0.13 * i as f64, false);
                s.adv_player_tick(p);
                s.world.set_game_time(s.world.game_time() + 1);
            }
            s.players.get_mut(&p).unwrap().snap.pos.on_ground = true;
            s.adv_player_tick(p);
            done(s, p, STICKY)
        };
        assert!(!fall(&mut s, 2.69, 40), "beside the honey but not touching it");
        assert!(!fall(&mut s, 3.5, 40), "on top of it (not beside)");
        assert!(fall(&mut s, 2.75, 40));
    }

    #[test]
    fn falls_after_wind_bursts() {
        use crate::game::mob::types_gen::id as ty;
        use crate::game::mob::SpawnReason;
        use crate::game::sim::explosion::{Blast, Interaction};
        const ROCKETS: &str = "minecraft:adventure/who_needs_rockets";
        let mut s = sim("adv-fall-blast");
        let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        s.adv_join(p);
        s.adv_player_tick(p);
        let at = |s: &mut Sim, y: f64, fall: f64| {
            let pl = s.players.get_mut(&p).unwrap();
            pl.snap.pos.y = y;
            pl.fall_distance = fall;
            s.adv_player_tick(p);
        };
        let burst = |s: &mut Sim, cause: Option<i32>| {
            at(s, -60.0, 0.0);
            s.explode_as([0.5, -60.0, 1.0], 1.2, false, Interaction::Trigger, cause, None, Blast::WindCharge);
        };
        let w = s.spawn_mob(ty::WIND_CHARGE, [0.5, -60.0, 1.5], SpawnReason::Command, None);
        // Five blocks up is not enough; the blast is used up by the fall that follows.
        burst(&mut s, Some(w));
        at(&mut s, -55.0, 0.1);
        at(&mut s, -52.0, 3.0);
        assert!(!done(&s, p, ROCKETS));
        at(&mut s, -60.0, 0.0);
        at(&mut s, -52.0, 0.1);
        assert!(!done(&s, p, ROCKETS), "no blast since the last fall");
        // A blast with no cause (a bed) or a fall starting below the hit does nothing.
        burst(&mut s, None);
        at(&mut s, -52.0, 0.1);
        assert!(!done(&s, p, ROCKETS), "not a wind charge");
        burst(&mut s, Some(w));
        at(&mut s, -61.0, 0.1);
        at(&mut s, -50.0, 0.0);
        at(&mut s, -50.0, 0.1);
        assert!(!done(&s, p, ROCKETS), "the fall started below the hit");
        // A wind charge bursts while it is out of the mob list: tested once it is back.
        let m = s.mobs.list.remove(&w).unwrap();
        burst(&mut s, Some(w));
        s.mobs.list.insert(w, m);
        s.adv_fire_later();
        at(&mut s, -52.5, 0.1);
        assert!(done(&s, p, ROCKETS));
    }
}
