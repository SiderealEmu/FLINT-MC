//! `AgeableMob` and `Animal` (growing up, falling in love, feeding, breeding) and the farm
//! animals: cows, pigs, chickens and sheep, with their 26.x variants and sound variants.

use crate::game::mob::drops::{self, About};
use super::{Behavior, Interact, Kind};
use crate::data::blocks::registry;
use crate::data::items;
use crate::game::ItemStack;
use crate::game::gameevent::GameEvent;
use crate::game::loot::This;
use crate::game::mob::blocks::PathType;
use crate::game::mob::goals::animal::{Breed, EatBlock, FollowParent, Tempt};
use crate::game::mob::goals::basic::{Float, LookAtPlayer, LookTarget, Panic, RandomLookAround, RandomStroll};
use crate::game::mob::scene::Ent;
use crate::game::mob::spawn::{Group, biome_in, finalize_base};
use crate::game::mob::steer::{self, Rider};
use crate::game::mob::types_gen::{attr, id as ty, meta};
use crate::game::mob::{Action, Cx, Damage, Difficulty, Mob, SpawnReason, Spawned, combat, convert, slot};
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::structure;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::OnceLock;
use uuid::Uuid;

// ----- tags -----

pub use crate::data::reloaded::{BlockTag, ItemTag};

/// An item id by name, looked up once.
pub struct ItemRef {
    name: &'static str,
    id: OnceLock<u16>,
}

impl ItemRef {
    pub const fn new(name: &'static str) -> ItemRef {
        ItemRef { name, id: OnceLock::new() }
    }
    pub fn id(&self) -> u16 {
        *self.id.get_or_init(|| items::item_id(self.name).unwrap_or(u16::MAX))
    }
    pub fn is(&self, item: u16) -> bool {
        item == self.id()
    }
}

/// Whether an entity type is in an entity type tag.
pub fn entity_in(t: u16, tag: &str) -> bool {
    crate::data::entity_tags::get(tag).has(crate::game::mob::types::get(t).name)
}

static GOLDEN_DANDELION: ItemRef = ItemRef::new("golden_dandelion");
static BUCKET: ItemRef = ItemRef::new("bucket");
static MILK_BUCKET: ItemRef = ItemRef::new("milk_bucket");
static SHEARS: ItemRef = ItemRef::new("shears");

pub fn is_shears(item: u16) -> bool {
    SHEARS.is(item)
}
static CARROT_ON_A_STICK: ItemRef = ItemRef::new("carrot_on_a_stick");
static COW_FOOD: ItemTag = ItemTag::new("cow_food");
static PIG_FOOD: ItemTag = ItemTag::new("pig_food");
static CHICKEN_FOOD: ItemTag = ItemTag::new("chicken_food");
static SHEEP_FOOD: ItemTag = ItemTag::new("sheep_food");
static SHEEP_WOOL_DYES: ItemTag = ItemTag::new("sheep_wool_dyes");

pub(super) fn cow_food(i: u16) -> bool {
    COW_FOOD.has(i)
}
fn pig_food(i: u16) -> bool {
    PIG_FOOD.has(i)
}
fn chicken_food(i: u16) -> bool {
    CHICKEN_FOOD.has(i)
}
fn sheep_food(i: u16) -> bool {
    SHEEP_FOOD.has(i)
}
fn carrot_on_a_stick(i: u16) -> bool {
    CARROT_ON_A_STICK.is(i)
}

// ----- AgeableMob -----

/// `AgeableMob.BABY_START_AGE`.
pub const BABY_START_AGE: i32 = -24000;
/// `Animal.PARENT_AGE_AFTER_BREEDING`.
pub const PARENT_AGE_AFTER_BREEDING: i32 = 6000;

/// `AgeableMob.getSpeedUpSecondsWhenFeeding`.
pub fn speed_up_seconds(ticks_until_adult: i32) -> i32 {
    ((ticks_until_adult / 20) as f32 * 0.1) as i32
}

pub fn age_locked(m: &Mob) -> bool {
    m.data.bool(meta::AGEABLE_MOB_AGE_LOCKED)
}

/// `AgeableMob.canAgeUp`.
pub fn can_age_up(m: &Mob) -> bool {
    m.is_baby() && !age_locked(m)
}

/// `AgeableMob.ageUp`: grow up by `seconds` (feeding remembers it as forced age).
pub fn age_up(m: &mut Mob, seconds: i32, forced: bool) {
    let old = m.baby_age;
    let age = (old + seconds * 20).min(0);
    let delta = age - old;
    m.set_baby_age(age);
    if forced {
        m.forced_age += delta;
        if m.forced_age_timer == 0 {
            m.forced_age_timer = 40;
        }
    }
    if m.baby_age == 0 {
        let f = m.forced_age;
        m.set_baby_age(f);
    }
}

/// The `AgeableMob.aiStep` work after `Mob.aiStep`: babies grow up, parents count down
/// until they can breed again.
pub fn ageable_ai_step(m: &mut Mob, cx: &mut Cx) {
    if m.forced_age_timer > 0 {
        if m.forced_age_timer % 4 == 0 {
            let p = random_point(m, 1.0, 0.5);
            cx.push(Action::Particle { name: "happy_villager", pos: p });
        }
        m.forced_age_timer -= 1;
    }
    if m.alive() {
        let age = m.baby_age;
        if can_age_up(m) {
            m.set_baby_age(age + 1);
        } else if age > 0 {
            m.set_baby_age(age - 1);
        }
    }
    let locked = age_locked(m);
    age_lock_particles(m, cx, locked);
}

/// `AgeableMob.makeAgeLockedParticle`: two seconds of particles after a golden dandelion.
pub fn age_lock_particles(m: &mut Mob, cx: &mut Cx, locked: bool) {
    if m.age_lock_timer > 0 {
        if m.age_lock_timer % 2 == 0 {
            let mut p = random_point(m, 1.0, 0.0);
            p[1] = m.pos[1] + m.height() * (2.0 * m.rng.double() - 1.0) * 0.2 + m.height() + if locked { 0.2 } else { 0.0 };
            cx.push(Action::Particle { name: if locked { "pause_mob_growth" } else { "reset_mob_growth" }, pos: p });
        }
        m.age_lock_timer -= 1;
    }
}

/// `getRandomX(1.0)`, `getRandomY() + dy`, `getRandomZ(1.0)`.
fn random_point(m: &mut Mob, spread: f64, dy: f64) -> [f64; 3] {
    let (w, h) = (m.width(), m.height());
    let x = m.pos[0] + w * (2.0 * m.rng.double() - 1.0) * spread;
    let y = m.pos[1] + h * m.rng.double() + dy;
    let z = m.pos[2] + w * (2.0 * m.rng.double() - 1.0) * spread;
    [x, y, z]
}

/// `AgeableMob.canUseGoldenDandelion`: a golden dandelion stops a baby from growing up, or
/// lets it go on.
pub fn golden_dandelion_works(m: &Mob, item: &ItemStack) -> bool {
    GOLDEN_DANDELION.is(item.id) && (m.is_baby() || m.ty == ty::TADPOLE) && m.age_lock_timer == 0 && !entity_in(m.ty, "cannot_be_age_locked")
}

/// `AgeableMob.mobInteract`: a golden dandelion stops (or restarts) a baby growing up.
pub fn ageable_interact(m: &mut Mob, cx: &mut Cx, player: &Ent, item: &ItemStack) -> Interact {
    if golden_dandelion_works(m, item) {
        let locked = !age_locked(m);
        m.data.set_bool(meta::AGEABLE_MOB_AGE_LOCKED, locked);
        m.set_baby_age(m.b.baby_start_age());
        return age_lock_changed(m, cx, player, item, locked);
    }
    Interact::Pass
}

/// The rest of `AgeableMob.setAgeLocked`, once the mob's age was set back.
pub fn age_lock_changed(m: &mut Mob, cx: &mut Cx, player: &Ent, item: &ItemStack, locked: bool) -> Interact {
    m.age_lock_timer = 40;
    if locked {
        m.persistent = true;
    }
    if !m.silent {
        let p = m.block_pos();
        let at = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
        let java = if locked { "item.golden_dandelion.use" } else { "item.golden_dandelion.unuse" };
        let bedrock = if locked { "pause_growth" } else { "reset_growth" };
        cx.push(Action::Sound { java, bedrock, pos: at, volume: 1.0, pitch: 1.0, source: 7, mob: None, block: 0 });
    }
    // BDS 1.26.71 shows it with one particle of its own over the head.
    cx.push(Action::BedrockEvent { pos: [m.pos[0], m.pos[1] + m.height(), m.pos[2]], id: GENERIC_PARTICLE, data: if locked { 99 } else { 100 } });
    Interact::Consume(use_item(item, player))
}

/// `Mob.usePlayerItem` / `ItemStack.consume(1, player)`: the held stack after using one.
/// Creative players keep theirs (the sim puts the count back, as vanilla's `interactOn` does).
pub fn use_item(item: &ItemStack, _player: &Ent) -> ItemStack {
    let mut s = item.clone();
    s.shrink(1);
    s
}

// ----- Animal -----

/// Bedrock's level event for one particle of the kind in its data.
pub const GENERIC_PARTICLE: i32 = 2009;

/// The `Animal.aiStep` work: love wears off (and never lasts outside adulthood).
pub fn animal_ai_step(m: &mut Mob, cx: &mut Cx) {
    if m.baby_age != 0 && m.in_love != 0 {
        m.in_love = 0;
    }
    if m.in_love > 0 {
        m.in_love -= 1;
        // As often as BDS 1.26.71 shows them, the first nine ticks after the meal.
        if m.in_love % 16 == 15 {
            cx.push(Action::Hearts { id: m.id });
        }
    }
    m.data.set_in_love(m.in_love > 0);
}

/// A dye that is used up on a mob, as Bedrock players hear it (BDS 1.26.71).
pub fn dye_heard(m: &Mob, cx: &mut Cx) {
    cx.push(Action::BedrockEvent { pos: m.pos, id: 1065, data: 0 });
}

/// The cry of a young one that came into the world by breeding or an egg (BDS 1.26.71; Java has none).
pub fn born_heard(child: &Mob, cx: &mut Cx) {
    cx.push(Action::Sound { java: "", bedrock: "born", pos: child.pos, volume: 1.0, pitch: 1.0, source: 6, mob: Some((child.ty, true)), block: 0 });
}

/// `Animal.customServerAiStep`.
pub fn animal_custom_ai(m: &mut Mob) {
    if m.baby_age != 0 && m.in_love != 0 {
        m.in_love = 0;
    }
}

/// `Animal.setInLove`: ten hearts' worth of love (30 seconds), shown with hearts.
pub fn set_in_love(m: &mut Mob, cx: &mut Cx, cause: Option<Uuid>) {
    m.in_love = 600;
    if cause.is_some() {
        m.love_cause = cause;
    }
    cx.push(Action::EntityEvent { id: m.id, event: 18 });
}

/// `Animal.mobInteract`: food makes an adult fall in love and a baby grow up faster.
pub fn animal_interact(m: &mut Mob, cx: &mut Cx, player: &Ent, item: &ItemStack) -> Interact {
    let b = m.b;
    if !item.is_empty() && b.is_food(m, item) {
        let age = m.baby_age;
        if player.player && age == 0 && b.can_fall_in_love(m) {
            let left = use_item(item, player);
            set_in_love(m, cx, Some(player.uuid));
            b.eating_sound(m, cx);
            return Interact::Consume(left);
        }
        if can_age_up(m) {
            let left = use_item(item, player);
            age_up(m, speed_up_seconds(-age), true);
            b.eating_sound(m, cx);
            return Interact::Consume(left);
        }
    }
    ageable_interact(m, cx, player, item)
}

/// `Animal.spawnChildFromBreeding` and `finalizeSpawnChildFromBreeding`: `a` found `b`.
/// Only the partner's love counts, as in `BreedGoal.canContinueToUse`: an animal that lost its
/// own on the way (it was hurt) still breeds. Nothing happens if the two already bred this tick
/// (the love is used up). Tells if they bred.
pub fn spawn_child_from_breeding(a: &mut Mob, b: &mut Mob, cx: &mut Cx) -> bool {
    if b.in_love <= 0 || !a.alive() || !b.alive() {
        return false;
    }
    let beh = a.b;
    if beh.breed(a, b, cx) {
        return true;
    }
    let Some(mut child) = beh.offspring(a, Some(b), cx) else { return false };
    super::super::own::like(a, &mut child);
    child.set_baby_age(child.b.baby_start_age());
    child.pos = a.pos;
    child.old_pos = a.pos;
    child.yaw = 0.0;
    child.pitch = 0.0;
    child.old_yaw = 0.0;
    a.set_baby_age(PARENT_AGE_AFTER_BREEDING);
    b.set_baby_age(PARENT_AGE_AFTER_BREEDING);
    a.in_love = 0;
    b.in_love = 0;
    cx.push(Action::EntityEvent { id: a.id, event: 18 });
    if cx.mob_drops {
        let xp = a.rng.int(7) + 1;
        cx.push(Action::Xp { pos: a.pos, amount: xp });
    }
    born_heard(&child, cx);
    cx.push(Action::Spawn(Spawned(Box::new(child))));
    true
}

/// The goals of cows, chickens and other plain farm animals (`AbstractCow.registerGoals`).
pub(super) fn farm_goals(m: &mut Mob, panic: f64, tempt: f64, food: fn(u16) -> bool, follow: f64) {
    let float = Float::new(m);
    m.ai.goals.add(0, float);
    m.ai.goals.add(1, Panic::new(panic));
    m.ai.goals.add(2, Breed::new(1.0));
    m.ai.goals.add(3, Tempt::new(tempt, food, false));
    m.ai.goals.add(4, FollowParent::new(follow));
    m.ai.goals.add(5, RandomStroll::avoiding_water(1.0));
    m.ai.goals.add(6, LookAtPlayer::new(LookTarget::Player, 6.0));
    m.ai.goals.add(7, RandomLookAround::new());
}

/// 26.x babies have their own sizes (`BABY_DIMENSIONS`) instead of half the adult's.
pub fn baby_dims(m: &Mob, baby: (f32, f32, f32)) -> (f32, f32, f32) {
    if m.is_baby() { baby } else { (m.t.width, m.t.height, m.t.eye) }
}

// ----- variants -----

/// A variant registry's entries in network order (the order clients number them).
pub fn variant_names(registry: &str) -> &'static [&'static str] {
    crate::data::java_registry(registry)
}

pub fn variant_id(registry: &str, name: &str) -> Option<i32> {
    let n = name.strip_prefix("minecraft:").unwrap_or(name);
    variant_names(registry).iter().position(|e| *e == n).map(|i| i as i32)
}

pub fn variant_name(registry: &str, id: i32) -> Option<&'static str> {
    variant_names(registry).get(id as usize).copied()
}

/// Each entry's spawn selectors: (priority, condition or null).
fn variant_selectors(registry: &'static str) -> &'static [Vec<(i32, serde_json::Value)>] {
    static C: OnceLock<Mutex<HashMap<&'static str, &'static [Vec<(i32, serde_json::Value)>]>>> = OnceLock::new();
    let mut c = C.get_or_init(|| Mutex::new(HashMap::new())).lock();
    c.entry(registry).or_insert_with(|| {
        let v: Vec<Vec<(i32, serde_json::Value)>> = variant_names(registry)
            .iter()
            .map(|n| {
                let j = items::datapack_json(&format!("{registry}/{n}")).unwrap_or_default();
                j["spawn_conditions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|s| (s["priority"].as_i64().unwrap_or(0) as i32, s["condition"].clone()))
                    .collect()
            })
            .collect();
        Box::leak(v.into_boxed_slice())
    })
}

/// A spawn condition of a variant (`SpawnCondition`) at a position.
fn spawn_condition(c: &serde_json::Value, cx: &Cx, p: [i32; 3]) -> bool {
    use serde_json::Value;
    if c.is_null() {
        return true;
    }
    let t = c["type"].as_str().unwrap_or("");
    match t.strip_prefix("minecraft:").unwrap_or(t) {
        "biome" => {
            let b = cx.view.biome(p[0], p[1], p[2]);
            let name = registry().biomes.get(b as usize).map_or("", |e| e.0);
            let name = name.strip_prefix("minecraft:").unwrap_or(name);
            let one = |s: &str| match s.strip_prefix('#') {
                Some(tag) => biome_in(b, tag.strip_prefix("minecraft:").unwrap_or(tag)),
                None => s.strip_prefix("minecraft:").unwrap_or(s) == name,
            };
            match &c["biomes"] {
                Value::String(s) => one(s),
                Value::Array(l) => l.iter().filter_map(|v| v.as_str()).any(one),
                _ => false,
            }
        }
        "moon_brightness" => {
            let b = cx.moon_brightness(p) as f64;
            let r = &c["range"];
            match r {
                Value::Number(n) => n.as_f64() == Some(b),
                _ => r["min"].as_f64().is_none_or(|v| b >= v) && r["max"].as_f64().is_none_or(|v| b <= v),
            }
        }
        "structure" => cx.view.structure_piece_at(p, &structure::named(&c["structures"])),
        _ => false,
    }
}

/// `VariantUtils.selectVariantToSpawn`: the entries whose best matching spawn condition has
/// the highest priority, one of them at random.
pub fn select_variant(registry: &'static str, m: &mut Mob, cx: &Cx) -> Option<i32> {
    let sel = variant_selectors(registry);
    let mut all: Vec<(i32, usize, &serde_json::Value)> = Vec::new();
    for (i, s) in sel.iter().enumerate() {
        for (prio, c) in s {
            all.push((*prio, i, c));
        }
    }
    all.sort_by(|a, b| b.0.cmp(&a.0));
    let p = m.block_pos();
    let mut highest = i32::MIN;
    let mut kept = Vec::new();
    for (prio, i, c) in all {
        if prio < highest {
            continue;
        }
        if spawn_condition(c, cx, p) {
            highest = prio;
            kept.push(i);
        }
    }
    if kept.is_empty() {
        return None;
    }
    Some(kept[m.rng.int(kept.len() as i32) as usize] as i32)
}

/// One set of a sound variant's sounds (adult or baby); empty when the variant has none.
#[derive(Clone, Copy, Default)]
pub struct SoundSet {
    pub ambient: &'static str,
    pub hurt: &'static str,
    pub death: &'static str,
    pub eat: &'static str,
    pub step: &'static str,
    pub growl: &'static str,
    pub pant: &'static str,
    pub whine: &'static str,
    pub stray_ambient: &'static str,
    pub hiss: &'static str,
    pub beg: &'static str,
    pub purr: &'static str,
    pub purreow: &'static str,
}

/// A sound variant registry's entries: (adult sounds, baby sounds).
pub fn sound_sets(registry: &'static str) -> &'static [(SoundSet, SoundSet)] {
    static C: OnceLock<Mutex<HashMap<&'static str, &'static [(SoundSet, SoundSet)]>>> = OnceLock::new();
    let mut c = C.get_or_init(|| Mutex::new(HashMap::new())).lock();
    c.entry(registry).or_insert_with(|| {
        let leak = |v: &serde_json::Value| -> &'static str {
            let s = v.as_str().unwrap_or("");
            let s = s.strip_prefix("minecraft:").unwrap_or(s);
            if s.is_empty() { "" } else { Box::leak(s.to_string().into_boxed_str()) }
        };
        let set = |j: &serde_json::Value| SoundSet {
            ambient: leak(&j["ambient_sound"]),
            hurt: leak(&j["hurt_sound"]),
            death: leak(&j["death_sound"]),
            eat: leak(&j["eat_sound"]),
            step: leak(&j["step_sound"]),
            growl: leak(&j["growl_sound"]),
            pant: leak(&j["pant_sound"]),
            whine: leak(&j["whine_sound"]),
            stray_ambient: leak(&j["stray_ambient_sound"]),
            hiss: leak(&j["hiss_sound"]),
            beg: leak(&j["beg_for_food_sound"]),
            purr: leak(&j["purr_sound"]),
            purreow: leak(&j["purreow_sound"]),
        };
        let v: Vec<(SoundSet, SoundSet)> = variant_names(registry)
            .iter()
            .map(|n| {
                let j = items::datapack_json(&format!("{registry}/{n}")).unwrap_or_default();
                if j.get("adult_sounds").is_some() { (set(&j["adult_sounds"]), set(&j["baby_sounds"])) } else { (set(&j), set(&j)) }
            })
            .collect();
        Box::leak(v.into_boxed_slice())
    })
}

/// A farm animal with a variant and a sound variant (cow, pig, chicken).
pub struct Farm {
    variant: (&'static str, u8),
    sound: (&'static str, u8),
}

impl Farm {
    fn sounds(&self, m: &Mob) -> SoundSet {
        let sets = sound_sets(self.sound.0);
        let i = m.data.int(self.sound.1) as usize;
        sets.get(i).map_or_else(SoundSet::default, |s| if m.is_baby() { s.1 } else { s.0 })
    }
    fn init(&self, m: &mut Mob) {
        if let Some(v) = variant_id(self.variant.0, "temperate") {
            m.data.set_int(self.variant.1, v);
        }
        if let Some(v) = variant_id(self.sound.0, "classic") {
            m.data.set_int(self.sound.1, v);
        }
    }
    fn finalize(&self, m: &mut Mob, cx: &mut Cx) {
        if let Some(v) = select_variant(self.variant.0, m, cx) {
            m.data.set_int(self.variant.1, v);
        }
        let n = variant_names(self.sound.0).len() as i32;
        if n > 0 {
            let v = m.rng.int(n);
            m.data.set_int(self.sound.1, v);
        }
    }
    /// A baby of `a` and `b` takes the variant of one of them.
    fn offspring(&self, a: &mut Mob, b: Option<&Mob>) -> Mob {
        let mut c = Mob::new(a.ty, 0, a.pos, SpawnReason::Breeding);
        let mine = a.data.int(self.variant.1);
        let v = if a.rng.bool() { mine } else { b.map_or(mine, |b| b.data.int(self.variant.1)) };
        c.data.set_int(self.variant.1, v);
        c
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        if let Some(n) = variant_name(self.variant.0, m.data.int(self.variant.1)) {
            c.insert("variant", Tag::String(crate::data::start_files::full(n)));
        }
        if let Some(n) = variant_name(self.sound.0, m.data.int(self.sound.1)) {
            c.insert("sound_variant", Tag::String(crate::data::start_files::full(n)));
        }
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        if let Some(v) = c.str("variant").and_then(|n| variant_id(self.variant.0, n)) {
            m.data.set_int(self.variant.1, v);
        }
        if let Some(v) = c.str("sound_variant").and_then(|n| variant_id(self.sound.0, n)) {
            m.data.set_int(self.sound.1, v);
        }
    }
    fn loot_this(&self, m: &Mob, t: &mut This) {
        let reg = self.variant.0.trim_end_matches("_variant");
        if let Some(n) = variant_name(self.variant.0, m.data.int(self.variant.1)) {
            t.components.push((format!("{reg}/variant"), n.to_string()));
        }
    }
}

pub fn hurt_or_default(s: &'static str) -> &'static str {
    if s.is_empty() { "entity.generic.hurt" } else { s }
}
pub fn death_or_default(s: &'static str) -> &'static str {
    if s.is_empty() { "entity.generic.death" } else { s }
}

// ----- cows -----

/// Milking as Bedrock players hear it: from the animal (BDS 1.26.71), not the player as on Java.
pub fn milk_heard(m: &Mob, cx: &mut Cx, bedrock: &'static str) {
    cx.push(Action::Sound { java: "", bedrock, pos: m.pos, volume: 1.0, pitch: 1.0, source: 7, mob: Some((m.ty, false)), block: 0 });
}

/// `AbstractCow.mobInteract`: a bucket held to a grown cow fills with milk.
pub(super) fn milk_with_bucket(m: &Mob, cx: &mut Cx, player: &Ent, item: &ItemStack) -> Option<Interact> {
    if !BUCKET.is(item.id) || m.is_baby() {
        return None;
    }
    cx.push(Action::SoundExcept { except: player.id, java: "entity.cow.milk", bedrock: "", pos: player.pos, volume: 1.0, pitch: 1.0, source: 7 });
    milk_heard(m, cx, "milk");
    Some(Interact::Fill(ItemStack::new(MILK_BUCKET.id(), 1)))
}

/// Shears in a player's hand are heard (`gameEvent(GameEvent.SHEAR, player)`).
pub fn shorn(m: &Mob, cx: &mut Cx, player: &Ent) {
    cx.push(Action::GameEvent { event: GameEvent::Shear, pos: m.pos, by: Some(player.id), state: None });
}

/// `dropFromGiftLootTable`: what an animal leaves behind on its own (a scute, a sneeze).
pub fn drop_gift(m: &mut Mob, cx: &mut Cx, table: &str) {
    drops::drop(m, cx, table, About::Gift);
}

/// `Cow`: milk with a bucket.
pub struct Cow(Farm);
pub static COW: Cow = Cow(Farm { variant: ("cow_variant", meta::COW_VARIANT), sound: ("cow_sound_variant", meta::COW_SOUND_VARIANT) });

impl Behavior for Cow {
    fn step_sound(&self, m: &mut Mob, cx: &mut Cx, _pos: [i32; 3], state: u16) {
        let s = self.0.sounds(m).step;
        if !s.is_empty() {
            cx.push(super::steps::step(m, s, 0.15, 1.0, state));
        }
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        baby_dims(m, (0.45, 0.7, 0.69))
    }
    fn create(&self, m: &mut Mob) {
        self.0.init(m);
    }
    fn goals(&self, m: &mut Mob) {
        farm_goals(m, 2.0, 1.25, cow_food, 1.25);
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        self.0.finalize(m, cx);
        finalize_base(m, cx, group);
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        cow_food(item.id)
    }
    fn offspring(&self, a: &mut Mob, b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        Some(self.0.offspring(a, b))
    }
    fn sound_volume(&self, _m: &Mob) -> f32 {
        0.4
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        (self.0.sounds(m).ambient, "ambient")
    }
    fn hurt_sound(&self, m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        (hurt_or_default(self.0.sounds(m).hurt), "hurt")
    }
    fn death_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        (death_or_default(self.0.sounds(m).death), "death")
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        milk_with_bucket(m, cx, player, item).unwrap_or_else(|| animal_interact(m, cx, player, item))
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        self.0.save(m, c);
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        self.0.load(m, c);
    }
    fn loot_this(&self, m: &Mob, t: &mut This) {
        self.0.loot_this(m, t);
    }
}

// ----- pigs -----

/// `Pig`: a saddled one goes where its rider's carrot on a stick does.
pub struct Pig(Farm);
pub static PIG: Pig = Pig(Farm { variant: ("pig_variant", meta::PIG_VARIANT), sound: ("pig_sound_variant", meta::PIG_SOUND_VARIANT) });

impl Behavior for Pig {
    fn step_sound(&self, m: &mut Mob, cx: &mut Cx, _pos: [i32; 3], state: u16) {
        let s = self.0.sounds(m).step;
        if !s.is_empty() {
            cx.push(super::steps::step(m, s, 0.15, 1.0, state));
        }
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        baby_dims(m, (0.45, 0.45, 0.40625))
    }
    fn create(&self, m: &mut Mob) {
        self.0.init(m);
    }
    fn goals(&self, m: &mut Mob) {
        let float = Float::new(m);
        m.ai.goals.add(0, float);
        m.ai.goals.add(1, Panic::new(1.25));
        m.ai.goals.add(3, Breed::new(1.0));
        m.ai.goals.add(4, Tempt::new(1.2, carrot_on_a_stick, false));
        m.ai.goals.add(4, Tempt::new(1.2, pig_food, false));
        m.ai.goals.add(5, FollowParent::new(1.1));
        m.ai.goals.add(6, RandomStroll::avoiding_water(1.0));
        m.ai.goals.add(7, LookAtPlayer::new(LookTarget::Player, 6.0));
        m.ai.goals.add(8, RandomLookAround::new());
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        self.0.finalize(m, cx);
        finalize_base(m, cx, group);
    }
    /// `thunderHit`: lightning makes a zombified piglin of it, that stays.
    fn thunder_hit(&self, m: &mut Mob, cx: &mut Cx, _bolt: i32) -> bool {
        if cx.difficulty == Difficulty::Peaceful {
            return false;
        }
        let mut z = convert::single(m, ty::ZOMBIFIED_PIGLIN, convert::Params { keep_equipment: false, preserve_loot: true });
        super::zombie::golden_weapon(&mut z);
        // (Java says nothing.)
        combat::mob_sound(m, cx, "", "mob.pig.death", 1.0, 1.0);
        z.persistent = true;
        convert::finish(m, cx, z);
        true
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        pig_food(item.id)
    }
    fn offspring(&self, a: &mut Mob, b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        Some(self.0.offspring(a, b))
    }
    fn eating_sound(&self, m: &mut Mob, cx: &mut Cx) {
        let s = self.0.sounds(m).eat;
        let (v, p) = (self.sound_volume(m), combat::voice_pitch(m));
        combat::mob_sound(m, cx, s, "eat", v, p);
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        (self.0.sounds(m).ambient, "ambient")
    }
    fn hurt_sound(&self, m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        (hurt_or_default(self.0.sounds(m).hurt), "hurt")
    }
    fn death_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        (death_or_default(self.0.sounds(m).death), "death")
    }
    fn can_use_slot(&self, m: &Mob, s: usize) -> bool {
        s != slot::SADDLE || (m.alive() && !m.is_baby())
    }
    /// `getControllingPassenger`: saddled, it goes where a player with a carrot on a stick
    /// looks.
    fn player_controlled(&self, m: &Mob, hands: [u16; 2]) -> bool {
        super::super::gear::wears(m, slot::SADDLE) && hands.contains(&CARROT_ON_A_STICK.id())
    }
    fn ridden_input(&self, _m: &Mob, _r: &Rider) -> [f64; 3] {
        [0.0, 0.0, 1.0]
    }
    fn tick_ridden(&self, m: &mut Mob, _cx: &mut Cx, _r: &Rider, _input: [f64; 3]) {
        steer::tick_boost(m);
    }
    fn ridden_speed(&self, m: &mut Mob, _r: &Rider) -> f32 {
        (m.attr(attr::MOVEMENT_SPEED) * 0.225 * steer::boost_factor(m) as f64) as f32
    }
    /// `Pig.mobInteract`: a saddled pig takes a rider (unless fed, sneaked at or taken);
    /// otherwise it is an animal, and a saddle used on it goes on.
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        let food = !item.is_empty() && self.is_food(m, item);
        if !food && super::super::gear::wears(m, slot::SADDLE) && m.passengers.is_empty() && !player.has(Ent::CROUCHING) {
            cx.push(Action::Mount { passenger: player.id, vehicle: m.id, force: false });
            return Interact::Success;
        }
        match animal_interact(m, cx, player, item) {
            Interact::Pass => super::super::interact::saddle(m, cx, item, "entity.pig.saddle"),
            r => r,
        }
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        self.0.save(m, c);
        steer::save_boost(m, c);
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        self.0.load(m, c);
        steer::load_boost(m, c);
    }
    fn loot_this(&self, m: &Mob, t: &mut This) {
        self.0.loot_this(m, t);
    }
}

// ----- chickens -----

/// `Chicken`: lays eggs, flutters down slowly, takes no fall damage.
pub struct Chicken(Farm);
pub static CHICKEN: Chicken =
    Chicken(Farm { variant: ("chicken_variant", meta::CHICKEN_VARIANT), sound: ("chicken_sound_variant", meta::CHICKEN_SOUND_VARIANT) });

fn new_chicken(egg_time: i32) -> Kind {
    Kind::Chicken { egg_time, jockey: false, flap_speed: 0.0, next_flap: 1.0 }
}

fn chicken_state(m: &mut Mob) -> (&mut i32, &mut bool) {
    if !matches!(m.kind, Kind::Chicken { .. }) {
        m.kind = new_chicken(6000);
    }
    match &mut m.kind {
        Kind::Chicken { egg_time, jockey, .. } => (egg_time, jockey),
        _ => unreachable!(),
    }
}

/// `Chicken.setChickenJockey` (no-op for other mobs).
pub fn set_chicken_jockey(m: &mut Mob, on: bool) {
    if m.ty == crate::game::mob::types_gen::id::CHICKEN {
        *chicken_state(m).1 = on;
    }
}

pub fn chicken_jockey(m: &Mob) -> bool {
    matches!(m.kind, Kind::Chicken { jockey: true, .. })
}

impl Behavior for Chicken {
    fn step_sound(&self, m: &mut Mob, cx: &mut Cx, _pos: [i32; 3], state: u16) {
        let s = self.0.sounds(m).step;
        if !s.is_empty() {
            cx.push(super::steps::step(m, s, 0.15, 1.0, state));
        }
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        baby_dims(m, (0.3, 0.4, 0.28125))
    }
    fn create(&self, m: &mut Mob) {
        self.0.init(m);
        m.ai.set_malus(PathType::Water, 0.0);
        let t = m.rng.int(6000) + 6000;
        m.kind = new_chicken(t);
    }
    fn goals(&self, m: &mut Mob) {
        farm_goals(m, 1.4, 1.0, chicken_food, 1.1);
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        self.0.finalize(m, cx);
        finalize_base(m, cx, group);
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        chicken_food(item.id)
    }
    fn offspring(&self, a: &mut Mob, b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        Some(self.0.offspring(a, b))
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        (self.0.sounds(m).ambient, "ambient")
    }
    fn hurt_sound(&self, m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        (hurt_or_default(self.0.sounds(m).hurt), "hurt")
    }
    fn death_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        (death_or_default(self.0.sounds(m).death), "death")
    }
    fn xp_reward(&self, m: &mut Mob, _cx: &mut Cx) -> i32 {
        if chicken_jockey(m) { 10 } else { 1 + m.rng.int(3) }
    }
    fn remove_when_far_away(&self, m: &Mob, _d: f64) -> bool {
        chicken_jockey(m)
    }
    /// It flaps in the air (clients make the sound, sculk hears it).
    fn is_flapping(&self, m: &Mob) -> bool {
        matches!(m.kind, Kind::Chicken { next_flap, .. } if m.fly_dist > next_flap)
    }
    fn on_flap(&self, m: &mut Mob, _cx: &mut Cx) {
        if let Kind::Chicken { flap_speed, next_flap, .. } = &mut m.kind {
            *next_flap = m.fly_dist + *flap_speed / 2.0;
        }
    }
    /// `Chicken.aiStep`: slow falling, and an egg every five to ten minutes.
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        if let Kind::Chicken { flap_speed, .. } = &mut m.kind {
            *flap_speed = (*flap_speed + (if m.on_ground { -1.0 } else { 4.0 }) * 0.3).clamp(0.0, 1.0);
        }
        if !m.on_ground && m.vel[1] < 0.0 {
            m.vel[1] *= 0.6;
        }
        if !m.alive() || m.is_baby() || chicken_jockey(m) {
            return;
        }
        let (egg, _) = chicken_state(m);
        *egg -= 1;
        if *egg > 0 {
            return;
        }
        drops::roll(m, cx, "gameplay/chicken_lay", About::Gift, |m, cx, got| {
            if got.is_empty() {
                return;
            }
            for s in got {
                combat::drop_item(m, cx, s);
            }
            let pitch = (m.rng.float() - m.rng.float()) * 0.2 + 1.0;
            combat::mob_sound(m, cx, "entity.chicken.egg", "plop", 1.0, pitch);
            cx.push(Action::GameEvent { event: GameEvent::EntityPlace, pos: m.pos, by: Some(m.id), state: None });
        });
        let t = m.rng.int(6000) + 6000;
        *chicken_state(m).0 = t;
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        animal_interact(m, cx, player, item)
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        self.0.save(m, c);
        if let Kind::Chicken { egg_time, jockey, .. } = m.kind {
            c.insert("IsChickenJockey", Tag::Byte(jockey as i8));
            c.insert("EggLayTime", Tag::Int(egg_time));
        }
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        self.0.load(m, c);
        let jockey = c.flag("IsChickenJockey");
        let (egg, j) = chicken_state(m);
        *j = jockey;
        if let Some(t) = c.int("EggLayTime") {
            *egg = t as i32;
        }
    }
    fn loot_this(&self, m: &Mob, t: &mut This) {
        self.0.loot_this(m, t);
    }
}

// ----- sheep -----

/// Dye colour names in id order (`DyeColor`).
pub const COLORS: [&str; 16] =
    ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];
const WHITE: u8 = 0;
const PINK: u8 = 6;
const GRAY: u8 = 7;
const LIGHT_GRAY: u8 = 8;
const BROWN: u8 = 12;
const BLACK: u8 = 15;

/// `Sheep`: wool in a colour, shearing, dyeing, and eating grass to grow it back.
pub struct Sheep;
pub static SHEEP: Sheep = Sheep;

pub fn sheep_color(m: &Mob) -> u8 {
    m.data.byte(meta::SHEEP_WOOL) & 15
}
pub fn sheep_sheared(m: &Mob) -> bool {
    m.data.byte(meta::SHEEP_WOOL) & 16 != 0
}
pub fn set_sheep_color(m: &mut Mob, c: u8) {
    let cur = m.data.byte(meta::SHEEP_WOOL);
    m.data.set_byte(meta::SHEEP_WOOL, (cur & 0xF0) | (c & 15));
}
pub fn set_sheep_sheared(m: &mut Mob, on: bool) {
    let cur = m.data.byte(meta::SHEEP_WOOL);
    m.data.set_byte(meta::SHEEP_WOOL, if on { cur | 16 } else { cur & !16 });
}

/// Whether this dye would give the sheep's wool another colour.
pub fn sheep_takes_dye(m: &Mob, item: &ItemStack) -> bool {
    SHEEP_WOOL_DYES.has(item.id) && !sheep_sheared(m) && crate::game::recipe::dye_color(item).is_some_and(|c| c != sheep_color(m))
}

/// `SheepColorSpawnRules.getSheepColor`: mostly the biome's common colour.
fn spawn_color(m: &mut Mob, cx: &Cx) -> u8 {
    let p = m.block_pos();
    let b = cx.view.biome(p[0], p[1], p[2]);
    let (rare, common): ([(u8, i32); 4], u8) = if biome_in(b, "spawns_warm_variant_farm_animals") {
        ([(GRAY, 5), (LIGHT_GRAY, 5), (WHITE, 5), (BLACK, 3)], BROWN)
    } else if biome_in(b, "spawns_cold_variant_farm_animals") {
        ([(LIGHT_GRAY, 5), (GRAY, 5), (WHITE, 5), (BROWN, 3)], BLACK)
    } else {
        ([(BLACK, 5), (GRAY, 5), (LIGHT_GRAY, 5), (BROWN, 3)], WHITE)
    };
    // WeightedList.getRandom: one draw over the total weight (18 + 82).
    let mut r = m.rng.int(100);
    for (c, w) in rare {
        if r < w {
            return c;
        }
        r -= w;
    }
    if m.rng.int(500) < 499 { common } else { PINK }
}

/// `DyeColor.getMixedColor`: what crafting the two parents' dyes together makes, else
/// one of the two.
pub fn mixed_color(a: u8, b: u8, rng: &mut crate::game::mob::Rng) -> u8 {
    let dye = |c: u8| items::item_id(&format!("{}_dye", COLORS[c as usize & 15]));
    if let (Some(x), Some(y)) = (dye(a), dye(b)) {
        let grid = [ItemStack::new(x, 1), ItemStack::new(y, 1)];
        if let Some((_, out)) = crate::game::recipe::recipes().craft(&grid, 2) {
            if let Some(c) = crate::game::recipe::dye_color(&out) {
                return c;
            }
        }
    }
    if rng.bool() { a } else { b }
}

impl Behavior for Sheep {
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        baby_dims(m, (0.45, 0.65, 0.65625))
    }
    fn goals(&self, m: &mut Mob) {
        let float = Float::new(m);
        m.ai.goals.add(0, float);
        m.ai.goals.add(1, Panic::new(1.25));
        m.ai.goals.add(2, Breed::new(1.0));
        m.ai.goals.add(3, Tempt::new(1.1, sheep_food, false));
        m.ai.goals.add(4, FollowParent::new(1.1));
        m.ai.goals.add(5, EatBlock::new());
        m.ai.goals.add(6, RandomStroll::avoiding_water(1.0));
        m.ai.goals.add(7, LookAtPlayer::new(LookTarget::Player, 6.0));
        m.ai.goals.add(8, RandomLookAround::new());
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        let c = spawn_color(m, cx);
        set_sheep_color(m, c);
        finalize_base(m, cx, group);
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        sheep_food(item.id)
    }
    fn offspring(&self, a: &mut Mob, b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        let mut c = Mob::new(a.ty, 0, a.pos, SpawnReason::Breeding);
        let mine = sheep_color(a);
        let color = mixed_color(mine, b.map_or(mine, sheep_color), &mut a.rng);
        set_sheep_color(&mut c, color);
        Some(c)
    }
    /// `Sheep.ate`: the wool grows back, and a baby grows up a minute sooner.
    fn ate(&self, m: &mut Mob, cx: &mut Cx) {
        cx.push(Action::GameEvent { event: crate::game::gameevent::GameEvent::Eat, pos: m.pos, by: Some(m.id), state: None });
        set_sheep_sheared(m, false);
        if can_age_up(m) {
            age_up(m, 60, false);
        }
    }
    fn shear(&self, m: &mut Mob, cx: &mut Cx, source: u8, tool: &ItemStack) -> bool {
        let ready = !sheep_sheared(m) && !m.is_baby();
        if ready {
            shear_sheep(m, cx, source, tool);
        }
        ready
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if SHEARS.is(item.id) {
            if self.shear(m, cx, 7, item) {
                shorn(m, cx, player);
                return Interact::Damage(1);
            }
            // (`CONSUME`: nothing to cut or to dye, but it was a click on a sheep.)
            return Interact::Silent;
        }
        if SHEEP_WOOL_DYES.has(item.id) && m.alive() && !sheep_sheared(m) {
            let Some(c) = crate::game::recipe::dye_color(item) else { return Interact::Silent };
            if c != sheep_color(m) {
                cx.push(Action::SoundFrom { id: m.id, java: "item.dye.use", bedrock: "", pos: m.pos, volume: 1.0, pitch: 1.0, source: 7, mob: None, except: Some(player.id) });
                dye_heard(m, cx);
                set_sheep_color(m, c);
                return Interact::Consume(use_item(item, player));
            }
            return Interact::Silent;
        }
        animal_interact(m, cx, player, item)
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("Sheared", Tag::Byte(sheep_sheared(m) as i8));
        c.insert("Color", Tag::Byte(sheep_color(m) as i8));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        let sheared = c.flag("Sheared");
        set_sheep_sheared(m, sheared);
        // (`DyeColor.byId`: white for numbers no dye has.)
        set_sheep_color(m, c.whole("Color").map(|c| c as i8).filter(|c| (0..16).contains(c)).unwrap_or(0) as u8);
    }
    fn loot_this(&self, m: &Mob, t: &mut This) {
        t.components.push(("sheep/color".to_string(), COLORS[sheep_color(m) as usize].to_string()));
        t.sheared = Some(sheep_sheared(m));
    }
}

/// `Sheep.shear`: wool from the shearing loot table pops off, and the sheep is bare.
/// `source` is the sound source (players 7, blocks 4 for dispensers).
pub fn shear_sheep(m: &mut Mob, cx: &mut Cx, source: u8, tool: &ItemStack) {
    cx.push(Action::SoundFrom { id: m.id, java: "entity.sheep.shear", bedrock: "shear", pos: m.pos, volume: 1.0, pitch: 1.0, source, mob: Some((m.ty, false)), except: None });
    drops::roll(m, cx, "shearing/sheep", About::Shearing(tool.clone()), |m, cx, got| {
        for wool in got {
            for _ in 0..wool.count {
                let mut vel = [m.rng.double() * 0.2 - 0.1, 0.2, m.rng.double() * 0.2 - 0.1];
                vel[0] += ((m.rng.float() - m.rng.float()) * 0.1) as f64;
                vel[1] += (m.rng.float() * 0.05) as f64;
                vel[2] += ((m.rng.float() - m.rng.float()) * 0.1) as f64;
                cx.push(Action::DropItem { pos: [m.pos[0], m.pos[1] + 1.0, m.pos[2]], stack: wool.with_count(1), vel: Some(vel) });
            }
        }
        set_sheep_sheared(m, true);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn food_tags() {
        let id = |n: &str| items::item_id(n).unwrap();
        assert!(cow_food(id("wheat")));
        assert!(pig_food(id("carrot")));
        assert!(chicken_food(id("wheat_seeds")));
        assert!(sheep_food(id("wheat")));
        assert!(carrot_on_a_stick(id("carrot_on_a_stick")));
    }
}

