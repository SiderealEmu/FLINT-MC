//! Advancement criteria triggers (vanilla `CriteriaTriggers` and each trigger's
//! `TriggerInstance`). Every criterion's conditions are read once per advancement set;
//! the game calls one of the `adv_*` functions below when the event happens, and each
//! listening criterion (its advancement and itself not done yet) whose conditions match
//! is awarded (`SimpleCriterionTrigger.trigger`: the trigger's own test, then `player`).

use super::predicate::LootCtx;
use super::*;
use crate::game::sim::turns::Asks;
use crate::game::advancement::Tree;
use crate::game::item::ItemStack;
use crate::game::predicate::{self as pred, Bounds, Cond, DamagePred, Distance, DmgSrcPred, EffectPred, Holders, ItemPred, LocPred, StateMatch, json_tag};
use crate::nbt::Tag;
use crate::world::dim::Dim;

pub(super) use crate::game::advancement_format::TRIGGERS;
use crate::game::advancement_format::{K, conditions};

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

/// One parsed condition field.
#[derive(Debug)]
pub(in crate::game::sim) enum F {
    Cond(Cond),
    Conds(Vec<Cond>),
    /// Boxed, as all are that are much larger than the others.
    Item(Box<ItemPred>),
    Items(Vec<ItemPred>),
    Bounds(Bounds),
    Int(i32),
    Holders(Holders),
    Component(Box<pred::CompPred>),
    State(Vec<(String, StateMatch)>),
    Id(String),
    Effects(Vec<(String, EffectPred)>),
    Damage(Box<DamagePred>),
    Source(Box<DmgSrcPred>),
    Distance(Box<Distance>),
    Location(Box<LocPred>),
    /// occupied, full, empty
    Slots(Box<[Bounds; 3]>),
}

fn ns(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

/// A set of recipes or loot tables: the ids in it. (One that is written out is no recipe a
/// player knows, and no table a container has.)
fn ids(t: &Tag, reg: &'static str) -> Holders {
    let one = |t: &Tag| t.as_str().map(ns);
    Holders(exact(match t {
        Tag::String(s) => match s.strip_prefix('#') {
            Some(tag) => crate::game::predicate::tag_members(reg, &ns(tag)).unwrap_or_default(),
            None => vec![ns(s)],
        },
        Tag::List(_, l) => l.iter().filter_map(one).collect(),
        _ => Vec::new(),
    }))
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
        K::Item => F::Item(Box::new(pred::item_pred(t)?)),
        K::Items => match t {
            Tag::List(_, l) => F::Items(exact(l.iter().map(pred::item_pred).collect::<Result<_, _>>()?)),
            _ => return Err("Not a list".into()),
        },
        K::Bounds | K::Numbers => F::Bounds(pred::bounds(t)?),
        K::Count => F::Int(t.as_i64().ok_or("Not a number")? as i32),
        K::Blocks => F::Holders(pred::holder_set(t, "block")?),
        K::State => F::State(pred::state_properties(t)?),
        K::Dim => F::Id(ns(t.as_str().ok_or("Not a string")?)),
        K::Recipes => F::Holders(ids(t, "recipe")),
        K::Tables => F::Holders(ids(t, "loot_table")),
        K::Potion => {
            // (Read as the same test of an item is: short ids and the like.)
            let test = |ty: &str, v: Tag| Tag::Compound(crate::nbt::Compound::of(vec![(ty.into(), v)]));
            F::Component(Box::new(pred::item_pred(&test("predicates", test("potion_contents", t.clone())))?.partial.pop().ok_or("Not a potion test")?))
        }
        K::Effects => F::Effects(pred::effects(t)?),
        K::Damage => F::Damage(Box::new(pred::damage(t)?)),
        K::Source => F::Source(Box::new(pred::damage_source(t)?)),
        K::Distance => F::Distance(Box::new(pred::distance(t)?)),
        K::Location => F::Location(Box::new(pred::location(t)?)),
        K::Slots => {
            let Tag::Compound(c) = t else { return Err("Not a map".into()) };
            let b = |k: &str| c.get(k).map(pred::bounds).transpose().map(Option::unwrap_or_default);
            F::Slots(Box::new([b("occupied")?, b("full")?, b("empty")?]))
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
    /// Its condition asks for nothing but the player's own advancements.
    by_progress: bool,
    /// The same for the biome and the dimension the player is in.
    by_biome: bool,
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
    /// The same of plugins' items, which have no number of their own, by their ids.
    inv_by_own: HashMap<String, Vec<u32>>,
    /// The other inventory_changed criteria (slot counts, several items).
    inv_rest: Vec<u32>,
    /// recipe_unlocked criteria by recipe id.
    recipe: HashMap<String, Vec<u32>>,
    /// Some advancement runs a function when it is earned.
    runs: bool,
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
    let runs = tree.list.iter().any(|a| a.rewards.function.is_some());
    let mut t = Triggers { by: (0..TRIGGERS.len()).map(|_| Vec::new()).collect(), runs, ..Default::default() };
    for (i, a) in tree.list.iter().enumerate() {
        for (k, mut c) in read.remove(&*a.id).unwrap_or_default() {
            c.adv = i;
            c.number = a.first + c.place as u32;
            t.by[k].push(c);
        }
    }
    t.by.iter_mut().for_each(Vec::shrink_to_fit);
    for (n, c) in t.by[kind::INVENTORY_CHANGED].iter().enumerate() {
        let items = c.items("items");
        let named = match items {
            [one] => one.items.as_ref().map(|h| &h.0),
            _ => None,
        };
        match named {
            Some(list) => {
                for id in list {
                    match crate::data::items::item_id(crate::command::reader::short_id(id)) {
                        Some(item) => t.inv_by_item.entry(item).or_default().push(n as u32),
                        None => t.inv_by_own.entry(id.clone()).or_default().push(n as u32),
                    }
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

fn parse_crit(place: usize, trigger: &str, asked: Option<&serde_json::Value>) -> Result<Crit, String> {
    let empty = serde_json::Map::new();
    let obj = match asked {
        None | Some(serde_json::Value::Null) => &empty,
        Some(serde_json::Value::Object(o)) => o,
        Some(_) => return Err("conditions are not an object".into()),
    };
    let player = match obj.get("player") {
        Some(v) => Some(Box::new(pred::condition(&json_tag(v)).map_err(|e| format!("player: {e}"))?)),
        None => None,
    };
    let mut f = Vec::new();
    for (key, k) in conditions(trigger) {
        match obj.get(*key) {
            Some(v) => f.push((*key, field(*k, &json_tag(v)).map_err(|e| format!("{key}: {e}"))?)),
            None if k.needed() => return Err(format!("No key {key}")),
            None => {}
        }
    }
    let by_progress = player.as_ref().is_some_and(|c| c.only_advancements());
    let by_biome = player.as_ref().is_some_and(|c| c.only_biomes());
    Ok(Crit { adv: 0, place, number: 0, player, by_progress, by_biome, f: exact(f) })
}

// ---------------------------------------------------------------- watching

/// Where something began that triggers ask of a player later on (vanilla keeps these in
/// `ServerPlayer`: `levitationStartPos`, `startingToFallPosition`, `enteredLavaOnVehiclePosition`).
#[derive(Default)]
#[cfg_attr(test, derive(Debug))]
pub(in crate::game) struct Began {
    levitation: Option<([f64; 3], u32)>,
    fall: Option<[f64; 3]>,
    lava: Option<[f64; 3]>,
    /// `currentExplosionImpactPos`: the last blast that hit the player, until a fall starts.
    explosion: Option<Box<Impact>>,
}

impl Began {
    /// They began to fall.
    pub(in crate::game::sim) fn falls(&self) -> bool {
        self.fall.is_some()
    }
}

/// What the triggers remember of the last look at a player.
#[derive(Default)]
pub(in crate::game::sim) struct Track {
    /// The recipes the player knew at the last look (recipe_unlocked fires for new ones).
    pub recipes: std::collections::HashSet<u16>,
    /// How far the player's advancements were when the criteria of a trigger that comes over and
    /// over (`tick`, `location`) were last asked (`Advancements::changes`).
    pub asked: [Option<u64>; 2],
    /// The biome they were in when those of `location` were.
    pub asked_in: Option<(crate::world::dim::Dim, u8)>,
}

/// Where the player's file keeps the last blast that hit them, and where they entered the Nether.
const IMPACT: &str = "last_explosion_impact_pos";
const ENTERED_NETHER: &str = "entered_nether_pos";

fn position(at: [f64; 3]) -> Tag {
    Tag::List(6, at.map(Tag::Double).to_vec())
}

/// Such a place, which is forgotten.
fn kept(p: &mut crate::game::player::Player, k: &str) -> Option<[f64; 3]> {
    let Tag::List(_, l) = p.extra.remove(k)? else { return None };
    l.iter().filter_map(Tag::as_f64).collect::<Vec<_>>().try_into().ok()
}

/// Where a blast hit the player, and which fall_after_explosion criteria its cause passed
/// (the cause, a wind charge or a creeper, is gone by the time the fall starts).
pub(in crate::game::sim) struct Impact {
    at: [f64; 3],
    trig: Arc<Triggers>,
    causes: Vec<usize>,
}

#[cfg(test)]
impl std::fmt::Debug for Impact {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:?}", self.at)
    }
}

/// A trigger to fire at the end of the tick.
pub(in crate::game::sim) enum Later {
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
    /// What a player has already, and all there is to listen for. (While the levels are apart it is known
    /// how the tick began: nobody else gives anything to the players of a level.)
    fn adv_known(&self, id: i32) -> (Option<&Arc<advcmd::Got>>, &Arc<Triggers>) {
        match self.without_cmd() {
            Some(a) => (a.away.iter().find(|p| p.id == id).and_then(|p| p.got.as_ref()), &a.seen.trig),
            None => (self.cmd.adv.got(id), &self.cmd.adv.trig),
        }
    }

    /// `SimpleCriterionTrigger.trigger`: award every listening criterion of trigger `t`
    /// (or of those listed in `only`) that passes `test` and then its `player` condition.
    /// Conditions are tested in the player's level, those of the deed where it was done.
    fn fire(&mut self, id: i32, t: usize, only: Option<&[u32]>, test: impl Fn(&Sim, &Ev) -> bool) {
        self.fire_then(id, t, only, test, |_| ());
    }

    /// `fire`, with something to do once all conditions were tested and before anything is awarded.
    fn fire_then(&mut self, id: i32, t: usize, only: Option<&[u32]>, test: impl Fn(&Sim, &Ev) -> bool, then: impl FnOnce(&mut Sim)) {
        let (Some(got), trig) = self.adv_known(id) else { return };
        if trig.get(t).is_empty() {
            return;
        }
        let (got, trig) = (got.clone(), trig.clone());
        // Vanilla tells of wear as it comes about: what was worn before this is told first.
        if t != kind::ITEM_DURABILITY_CHANGED && self.players.get(&id).is_some_and(|p| !p.wear_later.is_empty()) {
            self.adv_worn(id);
            return self.fire_then(id, t, only, test, then);
        }
        let list = trig.get(t);
        // Packs that count what one has collected ask for finished advancements every tick, some of
        // them thousands. The answers stay the same until the player's advancements change.
        let known = self.without_cmd().is_none();
        let again = [kind::TICK, kind::LOCATION].iter().position(|&k| k == t).filter(|_| known).is_some_and(|slot| {
            let now = self.cmd.adv.changes(id);
            self.cmd.adv.track(id).is_some_and(|track| std::mem::replace(&mut track.asked[slot], now) == now)
        });
        let place = |s: &Sim| s.players.get(&id).map(|p| [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z]);
        // A shot may hit when its owner is in another dimension: what it hit is not to be seen from there.
        let afar = if self.players.get_here(&id).is_some() { None } else { place(self) };
        let passed: Option<Vec<u32>> = afar.map(|pos| {
            let asked = only.map_or_else(|| (0..list.len() as u32).collect(), <[u32]>::to_vec);
            let passes = |c: &Crit| got.listening(c.adv, c.number) && test(self, &Ev { player: id, pos, crit: c });
            asked.into_iter().filter(|&n| passes(&list[n as usize])).collect()
        });
        if passed.as_ref().is_some_and(Vec::is_empty) {
            return;
        }
        let due: Vec<usize> = self.in_ent_level(id, |s| {
            let Some(pos) = place(s) else { return Vec::new() };
            let ctx = LootCtx { this: Some(id), origin: Some(pos), ..Default::default() };
            // (There is one criterion for nearly every biome.)
            let same_biome = t == kind::LOCATION && known && {
                let now = s.biome_around(pos).map(|b| (s.dim(), b));
                s.cmd.adv.track(id).is_some_and(|track| std::mem::replace(&mut track.asked_in, now) == now) && now.is_some()
            };
            let mut out = Vec::new();
            let mut check = |n: usize| {
                let c = &list[n];
                if again && (c.by_progress || same_biome && c.by_biome) {
                    #[cfg(test)]
                    assert!(!got.listening(c.adv, c.number) || !s.test_cond(c.player.as_ref().unwrap(), &ctx, 0), "a criterion came true and nobody asked");
                    return;
                }
                if got.listening(c.adv, c.number) && (passed.is_some() || test(s, &Ev { player: id, pos, crit: c })) && c.player.as_ref().is_none_or(|pc| s.test_cond(pc, &ctx, 0)) {
                    out.push(n);
                }
            };
            match passed.as_deref().or(only) {
                Some(l) => l.iter().for_each(|&n| check(n as usize)),
                None => (0..list.len()).for_each(&mut check),
            }
            out
        });
        then(self);
        for n in due {
            self.award(id, list[n].adv, list[n].place);
        }
    }

    /// Whether some criterion of trigger `t` listens to player `id` (skip costly work).
    pub(in crate::game::sim) fn adv_wants(&self, id: i32, t: usize) -> bool {
        let (Some(got), trig) = self.adv_known(id) else { return false };
        trig.get(t).iter().any(|c| got.listening(c.adv, c.number))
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

    /// The players' place among the entities of their level (`ServerPlayer.tick`): inventory_changed
    /// for what is new, tick, levitation, the start of a fall, a ride through lava, and then the news of
    /// their advancements for the client. So their functions come before the mobs' turns, those of the levels
    /// after this one, and what the tick brings the players themselves (`doTick`); what they summon has its
    /// first turn in the next tick. What is earned later on is told in the next tick, and not at all when
    /// a function that asks every tick takes it back. (Side by side with other levels all of this waits for the
    /// others only once there is something to award or to tell.)
    ///
    /// Who came into the level before all others, or has nothing to be asked, has it at once. The answer: who
    /// comes after some of the others, or after what they ride. (`frozen`: only players tick, and what
    /// carries them. `light`: the first of the items and falling blocks.)
    pub(in crate::game::sim) fn players_are_asked(&mut self, frozen: bool, light: Option<i32>) -> Asks {
        // (As they came into the level.)
        let mut here: Vec<_> = self.players.values().filter(|p| !p.body_gone()).map(|p| (p.level_place(), p.snap.id, p.vehicle.is_some())).collect();
        here.sort_unstable();
        let first = self.mobs.list.first_key_value().map(|m| *m.0).into_iter().chain(light).min().filter(|_| !frozen);
        let mut asks = Asks::default();
        for ((place, _), id, rides) in here {
            if (rides || first.is_some_and(|f| f <= place)) && self.adv_expects(id) {
                asks.later(place, id, rides);
            } else {
                self.is_asked(id);
            }
        }
        asks
    }

    /// Whether anybody else could notice when in a tick a player is asked.
    fn adv_expects(&self, id: i32) -> bool {
        let began = |b: &Began| b.levitation.is_some() || b.explosion.is_some() || b.lava.is_some();
        self.adv_wants(id, kind::TICK) || self.adv_known(id).1.runs && self.players.get(&id).is_some_and(|p| p.has_inventory_news() || began(&p.began))
    }

    /// A player's place among the entities (see `players_are_asked`).
    pub(in crate::game::sim) fn is_asked(&mut self, id: i32) {
        // (A function may have taken them elsewhere.)
        if self.players.get_here(&id).is_none() || !self.has_land(id) {
            return;
        }
        let back = self.place();
        self.adv_landed(id);
        self.tell_inventory(id);
        self.adv_player(id, kind::TICK);
        self.in_ent_level(id, |s| s.adv_goes_on(id));
        self.adv_news(id);
        self.go_back(back);
    }

    /// Whether some advancement runs a function.
    pub(in crate::game::sim) fn adv_runs_functions(&self) -> bool {
        self.without_cmd().map_or_else(|| &self.cmd.adv.trig, |a| &a.seen.trig).runs
    }

    /// As a player's own turn ends (`doTick`): what was worn, the end of a fall, location every 20
    /// ticks of the player's life.
    pub(in crate::game::sim) fn adv_player_tick(&mut self, id: i32) {
        self.adv_worn(id);
        self.adv_landed(id);
        let Some(age) = self.players.get(&id).map(|p| p.age) else { return };
        if age % 20 == 0 {
            self.adv_player(id, kind::LOCATION);
        }
    }

    /// item_durability_changed for what was worn since the last time, and what broke is counted.
    pub(in crate::game::sim) fn adv_worn(&mut self, id: i32) {
        fn there(s: &mut Sim, id: i32, slot: usize) -> Option<&mut ItemStack> {
            s.players.get_mut(&id).map(|p| &mut p.inv.slots[slot])
        }
        let worn = self.players.get_mut(&id).map(|p| std::mem::take(&mut p.wear_later)).unwrap_or_default();
        if worn.is_empty() {
            return;
        }
        let asked = self.adv_wants(id, kind::ITEM_DURABILITY_CHANGED);
        for (slot, stack, damage) in worn {
            let broken = damage >= stack.max_damage();
            if !asked {
                if broken {
                    self.award_item_stat(id, crate::game::stats::BROKEN, stack.id, 1);
                }
                continue;
            }
            // Vanilla tells of it first and wears the item then: meanwhile it is there as it was, a
            // piece that breaks is still worn, and what a function puts in its place stays.
            let after = there(self, id, slot).filter(|now| now.is_empty() || now.id == stack.id).map(|now| std::mem::replace(now, stack.clone()));
            self.adv_durability(id, &stack, damage);
            if let Some(after) = after
                && let Some(now) = there(self, id, slot).filter(|now| **now == stack)
            {
                *now = after;
            }
            if broken {
                self.award_item_stat(id, crate::game::stats::BROKEN, stack.id, 1);
            }
        }
    }

    /// `ServerPlayer.resetFallDistance`: a fall is over.
    fn adv_landed(&mut self, id: i32) {
        // (Who is not touched is not looked at anew: `Touched`.)
        if self.players.get(&id).is_none_or(|p| p.fell.is_none() && p.began.fall.is_none()) {
            return;
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        let Some(fell) = p.fell.take().or((p.fall_distance <= 0.0).then_some(0.0)) else { return };
        let health = p.health;
        let Some(start) = p.began.fall.take().filter(|_| health > 0.0) else { return };
        // (Told before the fall is forgotten.)
        let now = std::mem::replace(&mut p.fall_distance, fell);
        self.adv_distance(id, kind::FALL_FROM_HEIGHT, start);
        if let Some(p) = self.players.get_mut(&id) {
            p.fall_distance = now;
        }
    }

    /// What goes on or begins: levitation, a fall (`trackStartFallingPosition`), a ride through lava
    /// (`trackEnteredOrExitedLavaOnVehicle`).
    pub(super) fn adv_goes_on(&mut self, id: i32) {
        let at = |s: &Sim| s.players.get(&id).map(|p| [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z]);
        if let Some((p, (start, since))) = self.players.get(&id).and_then(|p| Some((p, p.began.levitation?))) {
            let ticks = p.age.wrapping_sub(since) as i32;
            self.adv_levitation(id, start, ticks);
        }
        let Some(pos) = at(self) else { return };
        if self.players.get(&id).is_some_and(|p| p.fall_distance > 0.0 && p.began.fall.is_none())
            && let Some(p) = self.players.get_mut(&id)
        {
            p.began.fall = Some(pos);
            let (known, saved) = (p.began.explosion.take(), kept(p, IMPACT));
            let blast = known.or_else(|| saved.map(|at| Box::new(Impact { at, trig: self.adv_known(id).1.clone(), causes: Vec::new() })));
            if let Some(b) = blast.filter(|b| b.at[1] <= pos[1]) {
                self.adv_fall_after_explosion(id, &b);
            }
        }
        let vehicle = self.players.get(&id).and_then(|p| p.vehicle);
        let in_lava = vehicle.is_some_and(|v| self.mob_in_lava(v));
        if !in_lava && self.players.get(&id).is_none_or(|p| p.began.lava.is_none()) {
            return;
        }
        let (pos, Some(p)) = (at(self), self.players.get_mut(&id)) else { return };
        let since = std::mem::replace(&mut p.began.lava, None).filter(|_| in_lava);
        p.began.lava = since.or(pos.filter(|_| in_lava));
        if let Some(start) = since {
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
        let trig = self.adv_known(id).1.clone();
        if trig.get(kind::INVENTORY_CHANGED).is_empty() {
            return;
        }
        // (In the order of the player's screen: the first of several that count is the one noted.)
        use crate::game::inventory::{FEET, HEAD, OFFHAND};
        for slot in (FEET..=HEAD).rev().chain(9..FEET).chain(0..9).chain([OFFHAND]) {
            if mask & (1u64 << slot) == 0 {
                continue;
            }
            let Some(p) = self.players.get(&id) else { return };
            let changed = p.inv.slots[slot].clone();
            // (The slots for a horse's armour and saddle count too: a player's are always empty.)
            let (mut full, mut empty, mut occupied) = (0, 2, 0);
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
                let theirs = match crate::plugin::content::item_id_of(&changed) {
                    Some(own) => trig.inv_by_own.get(own),
                    None => trig.inv_by_item.get(&changed.id),
                };
                if let Some(l) = theirs {
                    only.extend_from_slice(l);
                }
            }
            if only.is_empty() {
                continue;
            }
            only.sort_unstable();
            self.fire(id, kind::INVENTORY_CHANGED, Some(&only), |s, e| {
                if let Some(F::Slots(slots)) = e.crit.get("slots") {
                    let [o, f, em] = &**slots;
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
    pub(in crate::game::sim) fn adv_new_recipes(&mut self, id: i32) {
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
    pub(in crate::game::sim) fn adv_brewed(&mut self, id: i32, contents: &Tag) {
        self.fire(id, kind::BREWED_POTION, None, |_, e| match e.crit.get("potion") {
            Some(F::Component(p)) => crate::game::component_tests::matchers(None, std::slice::from_ref(&**p), &|_| Some(std::borrow::Cow::Borrowed(contents))),
            _ => true,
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
        // (`DefaultBlockInteractionTrigger` tells of no item and of nothing the block holds.)
        let bare = t == kind::DEFAULT_BLOCK_USE;
        let state = self.world.get_block(pos[0], pos[1], pos[2]);
        self.fire(id, t, None, |s, e| match e.crit.cond("location") {
            None => true,
            Some(c) => {
                let ctx = LootCtx {
                    this: Some(e.player),
                    origin: Some([pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5]),
                    block: Some((state, pos)),
                    block_entity: bare.then_some(None),
                    tool: (!bare).then(|| tool.clone()),
                    ..Default::default()
                };
                s.test_cond(c, &ctx, 0)
            }
        });
    }

    /// `ServerPlayerGameMode.useItemOn`: what the hand holds did something to the clicked
    /// block. Told once the click is over (`adv_click_over`), with the hand as it is then.
    pub(in crate::game::sim) fn adv_used_on_block(&mut self, pos: [i32; 3], stack: &ItemStack) {
        self.block_answered = Some((kind::ITEM_USED_ON_BLOCK, pos, stack.clone()));
    }

    /// The same for a block that answers whatever the hand holds (doors, buttons, chests).
    pub(in crate::game::sim) fn adv_block_answers(&mut self, pos: [i32; 3]) {
        self.block_answered = Some((kind::DEFAULT_BLOCK_USE, pos, ItemStack::EMPTY));
    }

    /// The end of a click on a block that did something: the trigger of its kind, then
    /// any_block_use (`handleUseItemOn`) with what is left in the hand.
    pub(in crate::game::sim) fn adv_click_over(&mut self, id: i32, left: impl FnOnce(&Sim) -> ItemStack) {
        if let Some((t, pos, stack)) = self.block_answered.take() {
            if t != kind::ANY_BLOCK_USE {
                self.adv_block_used(id, t, pos, &stack);
            }
            let left = left(self);
            self.adv_block_used(id, kind::ANY_BLOCK_USE, pos, &left);
        }
    }

    /// `EnterBlockTrigger`: the player is in a block, or went through it (`onInsideBlock`).
    pub(in crate::game::sim) fn adv_entered_block(&mut self, id: i32, state: u16) {
        let name = crate::data::blocks::registry().block_of(state).name;
        self.fire(id, kind::ENTER_BLOCK, None, |_, e| e.crit.holders("blocks").is_none_or(|b| b.has(name)) && StateMatch::all(e.crit.state(), state));
    }

    /// `SlideDownBlockTrigger`: sliding down a honey block (sim/player_blocks.rs).
    pub(in crate::game::sim) fn adv_slide_down(&mut self, id: i32, state: u16) {
        let name = crate::data::blocks::registry().block_of(state).name;
        self.fire(id, kind::SLIDE_DOWN_BLOCK, None, |_, e| e.crit.holders("blocks").is_none_or(|b| b.has(name)) && StateMatch::all(e.crit.state(), state));
    }

    /// `BeeNestDestroyedTrigger`: a nest or hive broken with this tool, holding bees.
    pub(in crate::game::sim) fn adv_bee_nest(&mut self, id: i32, state: u16, tool: &ItemStack, bees: i32) {
        let name = crate::data::blocks::registry().block_of(state).name;
        self.fire(id, kind::BEE_NEST_DESTROYED, None, |s, e| {
            e.crit.holders("blocks").is_none_or(|b| b.has(name)) && StateMatch::all(e.crit.state(), state) && s.adv_item_ok(e.crit.item("item"), tool) && e.crit.bounds("num_bees_inside").matches(bees as f64)
        });
    }

    /// `TargetBlockTrigger` for a projectile that is out of the mob list while it flies:
    /// fired once it is back.
    pub(in crate::game::sim) fn adv_target_hit_later(&mut self, id: i32, projectile: i32, signal: i32) {
        if self.adv_wants(id, kind::TARGET_HIT) {
            self.adv_later.push(Later::TargetHit { id, projectile, signal });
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
    pub(in crate::game::sim) fn adv_player_died(&mut self, id: i32, credit: Option<i32>, blow: &crate::game::mob::Damage) {
        let Some(killer) = credit.filter(|k| *k != id) else { return };
        self.adv_killed(id, kind::ENTITY_KILLED_PLAYER, Some(killer), blow);
        if self.players.contains_key(&killer) {
            self.adv_killed(killer, kind::PLAYER_KILLED_ENTITY, Some(id), blow);
        }
    }

    /// The blow that killed a mob (vanilla `getLastDamageSource`, else an attack of player `killer`).
    fn last_blow(&self, id: i32, killer: i32) -> crate::game::mob::Damage {
        let last = self.mobs.list.get(&id).and_then(|m| m.last_damage);
        last.unwrap_or(crate::game::mob::Damage::by(crate::game::DamageKind::PlayerAttack, killer))
    }

    /// A mob's death is put down to player `killer`: player_killed_entity.
    pub(in crate::game::sim) fn adv_mob_died(&mut self, id: i32, killer: i32) {
        self.adv_killed(killer, kind::PLAYER_KILLED_ENTITY, Some(id), &self.last_blow(id, killer));
    }

    /// A sculk catalyst took a dying mob's experience (`tryAwardItSpreadsAdvancement`: this goes to
    /// `getLastHurtByMob`, if that is a player).
    pub(in crate::game::sim) fn adv_catalyst_kill(&mut self, id: i32) {
        let by = self.players.get(&id).map_or_else(|| self.mobs.list.get(&id)?.last_hurt_by_uuid, |p| Some(p.hurt_by?.uuid));
        if let Some(killer) = by.and_then(|u| self.body_by_uuid(u)) {
            self.adv_killed(killer, kind::KILL_MOB_NEAR_SCULK_CATALYST, Some(id), &self.last_blow(id, killer));
        }
    }

    /// Fire the triggers that waited for the end of the tick (or for a flying projectile
    /// to be back in the mob list).
    pub(in crate::game::sim) fn adv_fire_later(&mut self) {
        for l in std::mem::take(&mut self.adv_later) {
            match l {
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

    /// `BredAnimalsTrigger`: the two parents, either way round, and the baby (none if they carry
    /// an egg home).
    pub(in crate::game::sim) fn adv_bred(&mut self, id: i32, parent: i32, partner: i32, child: Option<i32>) {
        self.fire(id, kind::BRED_ANIMALS, None, |s, e| {
            let are = |a: i32, b: i32| s.adv_entity_ok(e.crit.cond("parent"), e.pos, Some(a)) && s.adv_entity_ok(e.crit.cond("partner"), e.pos, Some(b));
            s.adv_entity_ok(e.crit.cond("child"), e.pos, child) && (are(parent, partner) || are(partner, parent))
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
        self.players.values().find(|p| p.snap.uuid == u && !p.body_gone()).map(|p| p.snap.id)
    }

    /// `CuredZombieVillagerTrigger`.
    pub(in crate::game::sim) fn adv_cured(&mut self, id: i32, zombie: i32, mut villager: Box<crate::game::mob::Mob>) -> Box<crate::game::mob::Mob> {
        if !self.adv_wants(id, kind::CURED_ZOMBIE_VILLAGER) {
            return villager;
        }
        if villager.id == 0 {
            villager.id = self.alloc_id();
        }
        // Told while the zombie villager is still there and the villager is not yet: that one is only looked at.
        let new = villager.id;
        let gone = |s: &mut Sim, gone: bool| {
            if let Some(m) = s.mobs.list.get_mut(&zombie) {
                m.removed = gone;
            }
        };
        gone(self, false);
        self.mobs.list.insert(new, villager);
        let mut back = None;
        let test = |s: &Sim, e: &Ev| s.adv_entity_ok(e.crit.cond("zombie"), e.pos, Some(zombie)) && s.adv_entity_ok(e.crit.cond("villager"), e.pos, Some(new));
        self.fire_then(id, kind::CURED_ZOMBIE_VILLAGER, None, test, |s| back = s.mobs.list.remove(&new));
        gone(self, true);
        back.or_else(|| self.mobs.list.remove(&new)).expect("the villager was put there")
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
                        && p.source.as_ref().is_none_or(|sp| predicate::cause(dmg).is_some_and(|a| s.entity_matches(sp, Some(e.pos), a, 0)))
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

    /// The same for a mob a player hurt (`Action::Harmed`).
    pub(in crate::game::sim) fn adv_mob_hurt(&mut self, victim: i32, dmg: &crate::game::mob::Damage, dealt: f32, taken: f32) {
        if let Some(a) = dmg.attacker.filter(|a| self.players.contains_key(a)) {
            self.adv_hurt(a, kind::PLAYER_HURT_ENTITY, dmg, dealt, taken, false, Some(victim));
        }
    }

    /// `onEffectAdded` and `onEffectsRemoved` for levitation: where and when it began.
    pub(in crate::game::sim) fn adv_levitates(&mut self, id: i32, on: bool) {
        let began = self.players.get(&id).filter(|_| on).map(|p| ([p.snap.pos.x, p.snap.pos.y, p.snap.pos.z], p.age));
        if let Some(p) = self.players.get_mut(&id) {
            p.began.levitation = began;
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
        self.adv_later.push(Later::Lightning { id, bolt, bystanders });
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
            (p.alive(), "minecraft:player")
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
        self.lend(arrow, |s| s.adv_killed_by_arrow(id, &victims, weapon.as_ref()));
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

    /// `SpearMobsTrigger`: how many mobs one spear charge hit, that many or more.
    pub(in crate::game::sim) fn adv_spear_mobs(&mut self, id: i32, count: i32) {
        self.fire(id, kind::SPEAR_MOBS, None, |_, e| e.crit.int("count").is_none_or(|c| count >= c));
    }

    // ---------- movement ----------

    /// `ChangeDimensionTrigger` and, back from the Nether, `nether_travel` (`DistanceTrigger`
    /// from where the player entered the Nether).
    /// `before`: where the player stood before the trip.
    pub(in crate::game::sim) fn adv_changed_dimension(&mut self, id: i32, from: Dim, to: Dim, before: [f64; 3]) {
        // (Where the Nether was entered is saved with the player.)
        if from == Dim::Overworld && to == Dim::Nether {
            if let Some(p) = self.players.get_mut(&id) {
                p.extra.insert(ENTERED_NETHER, position(before));
            }
        }
        let (fk, tk) = (from.key(), to.key());
        self.fire(id, kind::CHANGED_DIMENSION, None, |_, e| e.crit.id("from").is_none_or(|f| f == fk) && e.crit.id("to").is_none_or(|t| t == tk));
        if to != Dim::Nether {
            let entered = self.players.get_mut(&id).and_then(|p| kept(p, ENTERED_NETHER));
            if let Some(start) = entered.filter(|_| from == Dim::Nether && to == Dim::Overworld) {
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
            Some(c) if !self.has_ent(c) => self.adv_later.push(Later::Explosion { id, at, cause: c }),
            _ => self.adv_explosion_hit(id, at, cause),
        }
    }

    fn adv_explosion_hit(&mut self, id: i32, at: [f64; 3], cause: Option<i32>) {
        let trig = self.adv_known(id).1.clone();
        let causes = match cause {
            None => Vec::new(),
            Some(_) => self.in_ent_level(id, |s| {
                let pos = s.players.get(&id).map_or(at, |p| [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z]);
                let list = trig.get(kind::FALL_AFTER_EXPLOSION);
                (0..list.len()).filter(|&i| list[i].cond("cause").is_some_and(|c| s.adv_entity_ok(Some(c), pos, cause))).collect()
            }),
        };
        // (`last_explosion_impact_pos` is saved with the player; what caused it is not.)
        if let Some(p) = self.players.get_mut(&id) {
            p.began.explosion = Some(Box::new(Impact { at, trig, causes }));
            p.extra.insert(IMPACT, position(at));
        }
    }

    /// `FallAfterExplosionTrigger`: a fall that starts at or above where a blast hit.
    fn adv_fall_after_explosion(&mut self, id: i32, b: &Impact) {
        let same = Arc::ptr_eq(&b.trig, self.adv_known(id).1);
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

    /// What a tick asks of falls.
    fn looks(s: &mut Sim, p: i32) {
        s.adv_landed(p);
        s.adv_goes_on(p);
    }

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
    /// An item that a second command of the same tick takes away again was there.
    #[test]
    fn what_was_in_the_bag_for_a_moment_counts() {
        let mut s = sim("adv-moment");
        let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        s.adv_join(p);
        let chest = 102;
        assert!(s.set_entity_slot(p, chest, stack("elytra")));
        assert!(s.set_entity_slot(p, chest, stack("iron_chestplate")));
        assert!(done(&s, p, "minecraft:end/elytra") && done(&s, p, "minecraft:story/obtain_armor"));
    }

    #[test]
    fn game_events_earn_vanilla_advancements() {
        use crate::game::DamageKind;
        let mut s = sim("adv-triggers");
        let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        s.adv_join(p);
        // Stone Age: cobblestone in the inventory (inventory_changed with an item tag).
        assert!(!done(&s, p, "minecraft:story/mine_stone"));
        s.players.get_mut(&p).unwrap().inv.add(stack("cobblestone"));
        s.tell_inventory(p);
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
        // We Need to Go Deeper.
        s.tick_advancements();
        assert!(!done(&s, p, "minecraft:story/enter_the_nether"));
        let at = |x: f64| Pos { x, y: 70.0, z: 0.0, yaw: 0.0, pitch: 0.0, on_ground: false };
        s.players.get_mut(&p).unwrap().snap.pos.x = 100.0;
        s.change_dimension(p, Dim::Nether, at(12.0), false);
        assert!(done(&s, p, "minecraft:story/enter_the_nether"));
        assert_eq!(s.players[&p].extra.get(ENTERED_NETHER).and_then(Tag::as_list).map(|l| l[0].clone()), Some(Tag::Double(100.0)));
        // Subspace Bubble: 7000 blocks in the overworld from where the player entered the
        // Nether (nether_travel).
        s.change_dimension(p, Dim::Overworld, at(7099.0), false);
        assert!(!done(&s, p, "minecraft:nether/fast_travel"));
        for (to, x) in [(Dim::Nether, 12.0), (Dim::Overworld, 14100.0)] {
            s.change_dimension(p, to, at(x), false);
        }
        assert!(done(&s, p, "minecraft:nether/fast_travel"));
    }

    /// An arrow that nobody shot is what hit and who is behind it, and conditions can look at it.
    #[test]
    fn an_arrow_nobody_shot_is_its_own_cause() {
        use crate::game::sim::brain_tests::{nbt, run};
        let mut s = sim("adv-own-cause");
        let arrow = serde_json::json!({"entity_type": "arrow"});
        let kinds = [("own", serde_json::json!({"direct_entity": arrow, "source_entity": arrow, "is_direct": true})), ("another", serde_json::json!({"is_direct": false}))];
        for (name, ty) in kinds {
            let file = serde_json::json!({"criteria": {"a": {"trigger": "entity_hurt_player", "conditions": {"damage": {"type": ty}}}}});
            s.cmd.fns.add_advancement(&format!("test:{name}"), file);
        }
        let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        crate::game::sim::interact_tests::survival(&mut s, p);
        s.adv_join(p);
        s.summon_nbt("arrow", [0.5, -59.0, -1.5], &nbt("{Motion:[0d,0d,1.5d]}")).unwrap();
        run(&mut s, 5);
        assert!(s.players[&p].health < 20.0);
        assert_eq!(["test:own", "test:another"].map(|n| done(&s, p, n)), [true, false]);
    }

    /// Which of the triggers for clicks on blocks hear what (`ServerPlayerGameMode.useItemOn`
    /// and `handleUseItemOn`).
    #[test]
    fn clicks_on_blocks() {
        use crate::game::sim::redstone_tests::st;
        let mut s = sim("adv-clicks");
        for t in ["any_block_use", "default_block_use", "item_used_on_block"] {
            let file = serde_json::json!({"criteria": {"a": {"trigger": t}}});
            s.cmd.fns.add_advancement(&format!("test:{t}"), file);
        }
        let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        s.adv_join(p);
        let heard = |s: &mut Sim, block: u16, held: &str| {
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
        assert_eq!(heard(&mut s, st("stone", &[]), "item_frame"), [any, false, item]);
        assert_eq!(heard(&mut s, st("stone", &[]), "item_frame"), [any, false, item], "there is no room for a second one, and yet");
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
        looks(&mut s, p);
        {
            let pl = s.players.get_mut(&p).unwrap();
            pl.snap.pos.y = 320.0;
            pl.fall_distance = 0.5;
        }
        looks(&mut s, p);
        {
            let pl = s.players.get_mut(&p).unwrap();
            pl.snap.pos.y = -60.0;
            pl.fall_distance = 0.0;
        }
        looks(&mut s, p);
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
        let cured = s.mobs.list.remove(&v).unwrap();
        let cured = s.adv_cured(p, z, cured);
        assert!(cured.id == v && s.mobs.list.get(&v).is_none() && s.mobs.list[&z].removed, "the villager comes after it is told of");
        s.mobs.list.insert(v, cured);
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
        s.adv_brewed(p, &Tag::Compound(crate::nbt::Compound::new()));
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
            let at = |y: f64| Pos { x, y, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: false };
            s.players.get_mut(&p).unwrap().snap.pos = at(-46.0);
            for i in 1..ticks {
                s.moved(p, at(-46.0 - 0.13 * i as f64));
                s.player_environment(p);
                s.world.set_game_time(s.world.game_time() + 1);
            }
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
        looks(&mut s, p);
        let at = |s: &mut Sim, y: f64, fall: f64| {
            let pl = s.players.get_mut(&p).unwrap();
            pl.snap.pos.y = y;
            pl.fall_distance = fall;
            looks(s, p);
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
