//! Horses, donkeys, mules, skeleton horses and zombie horses (vanilla `AbstractHorse`,
//! `Horse`, `AbstractChestedHorse`, `Donkey`, `Mule`, `SkeletonHorse`, `ZombieHorse`).
//!
//! A wild horse throws its rider off until its temper is high enough, which riding and
//! feeding raise; then it is tame and takes a saddle, and a saddled one goes where its rider
//! steers (`mob::steer`). Speed, jump and health are each horse's own and pass to its foals.
//! Donkeys and mules carry a chest. A skeleton horse may be a trap: it waits under a
//! thunderstorm for a player to come near and turns into four skeleton horsemen.
//!
//! Llamas and camels are horses to vanilla as well; what they share is public here.

use super::animal::{self, ItemRef, ItemTag, ageable_interact, animal_interact};
use super::tame::{can_heal_naturally, heal_naturally};
use super::{Behavior, Interact, Kind};
use crate::data::blocks::registry;
use crate::data::sounds::block_sounds;
use crate::game::gameevent::GameEvent;
use crate::game::loot::This;
use crate::game::mob::goal::{Goal, adjusted, flag};
use crate::game::mob::goals::animal::{Breed, FollowParent, Tempt};
use crate::game::mob::goals::basic::{Float, LookAtPlayer, LookTarget, Panic, RandomLookAround, RandomStroll};
use crate::game::mob::goals::{nav, pos};
use crate::game::mob::scene::Ent;
use crate::game::mob::spawn::{Group, finalize_base};
use crate::game::mob::steer::Rider;
use crate::game::mob::types_gen::{attr, base, id as ty, meta};
use crate::game::mob::vehicle::Chest;
use crate::game::mob::vehicle::boat::key;
use crate::game::mob::{
    Action, BlockView, Cx, DEG, Damage, Jockey, Mob, Rng, SpawnReason, Spawned, combat, cos, difficulty, gear, lightning, motion, pickup, ride, sin, slot, view,
};
use crate::game::physics::Aabb;
use crate::game::{DamageKind, ItemStack};
use crate::goal_any;
use crate::nbt::{Compound, Tag};

/// Bits of the `DATA_ID_FLAGS` value.
const TAME: u8 = 2;
const BRED: u8 = 8;
const EATING: u8 = 16;
const STANDING: u8 = 32;
const OPEN_MOUTH: u8 = 64;

/// `getMaxTemper`.
const MAX_TEMPER: i32 = 100;
/// `SkeletonHorse.TRAP_MAX_LIFE`.
const TRAP_LIFE: i32 = 18000;
/// The slots of a donkey's chest (`getInventoryColumns` is 5, three rows).
const CHEST_SLOTS: usize = 15;
/// The least and most of what foals inherit: health, jump strength and speed
/// (`generateMaxHealth`, `generateJumpStrength`, `generateSpeed` at their ends).
const HEALTH_RANGE: (f64, f64) = (15.0, 30.0);
const JUMP_RANGE: (f64, f64) = (0.4_f32 as f64, (0.4_f32 as f64 + 0.2 + 0.2 + 0.2) as f32 as f64);
const SPEED_RANGE: (f64, f64) = ((0.45_f32 as f64 * 0.25) as f32 as f64, ((0.45_f32 as f64 + 0.3 + 0.3 + 0.3) * 0.25) as f32 as f64);

static HORSE_FOOD: ItemTag = ItemTag::new("horse_food");
static HORSE_TEMPT: ItemTag = ItemTag::new("horse_tempt_items");
static ZOMBIE_FOOD: ItemTag = ItemTag::new("zombie_horse_food");
static GOLDEN_DANDELION: ItemRef = ItemRef::new("golden_dandelion");
static CHEST: ItemRef = ItemRef::new("chest");

fn horse_tempt(i: u16) -> bool {
    HORSE_TEMPT.has(i)
}
fn zombie_tempt(i: u16) -> bool {
    ZOMBIE_FOOD.has(i)
}

/// What a horse remembers beyond its flags.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub temper: i32,
    /// `eatingCounter`: ticks its head has been down to the grass.
    pub eating: i32,
    /// `mouthCounter`: ticks since it opened its mouth (0: shut).
    pub mouth: i32,
    /// `standCounter`: ticks left on its hind legs.
    pub stand: i32,
    /// `standAnim` and its value a tick ago: the rider leans back with it.
    pub stand_anim: f32,
    pub stand_anim_o: f32,
    /// `allowStandSliding`: it reared to jump, so it keeps moving.
    pub slide: bool,
    /// `gallopSoundCounter`.
    pub gallop: i32,
    /// `playerJumpPendingScale`: the jump waiting for the ground.
    pub pending: f32,
    /// The chest's slots, for one that carries a chest.
    pub chest: Option<Box<Chest>>,
    /// A skeleton horse waiting for a player ("SkeletonTrap").
    pub trap: bool,
    pub trap_time: i32,
    /// Llamas: `didSpit`, the llama it walks behind (`caravanHead`), and the trader's own
    /// "DespawnDelay".
    pub spat: bool,
    pub caravan: Option<i32>,
    pub despawn_delay: i32,
    /// Camels: the game time it last sat down (negative) or stood up, the game time now, and
    /// the ticks until it can dash again (`camel`).
    pub pose_tick: i64,
    pub now: i64,
    pub dash_cooldown: i32,
}

pub fn state(m: &Mob) -> Option<&State> {
    match &m.kind {
        Kind::Horse(s) => Some(s),
        _ => None,
    }
}

pub fn state_mut(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Horse(_)) {
        m.kind = Kind::Horse(Box::default());
    }
    match &mut m.kind {
        Kind::Horse(s) => s,
        _ => unreachable!(),
    }
}

/// The chest a mount carries.
pub fn chest(m: &Mob) -> Option<&Chest> {
    state(m)?.chest.as_deref()
}
pub fn chest_mut(m: &mut Mob) -> Option<&mut Chest> {
    match &mut m.kind {
        Kind::Horse(s) => s.chest.as_deref_mut(),
        _ => None,
    }
}

/// `setChest` with `createInventory`.
pub fn set_chest(m: &mut Mob, slots: Option<usize>) {
    m.data.set_bool(meta::ABSTRACT_CHESTED_HORSE_ID_CHEST, slots.is_some());
    state_mut(m).chest = slots.map(|n| Box::new(Chest::new(n)));
    m.gear_version = m.gear_version.wrapping_add(1);
}

/// `equipChest`: an empty chest of the size this one carries (llamas by their strength).
pub fn add_chest(m: &mut Mob) {
    let slots = chest_slots(m);
    set_chest(m, Some(slots));
}

/// `getInventoryColumns` in three rows: a llama's strength, else five.
fn chest_slots(m: &Mob) -> usize {
    if m.t.is_a(base::LLAMA) { super::llama::strength(m) as usize * 3 } else { CHEST_SLOTS }
}

/// `getChestEquipSound`.
pub fn chest_sound(mount: u16) -> &'static str {
    match mount {
        ty::MULE => "entity.mule.chest",
        ty::LLAMA | ty::TRADER_LLAMA => "entity.llama.chest",
        _ => "entity.donkey.chest",
    }
}

fn has_flag(m: &Mob, f: u8) -> bool {
    m.data.flag(meta::ABSTRACT_HORSE_ID_FLAGS, f)
}
fn set_flag(m: &mut Mob, f: u8, on: bool) {
    m.data.set_flag(meta::ABSTRACT_HORSE_ID_FLAGS, f, on);
}
pub fn is_tamed(m: &Mob) -> bool {
    // (Camels are born tame, whatever the flag says.)
    has_flag(m, TAME) || matches!(m.ty, ty::CAMEL | ty::CAMEL_HUSK)
}
pub fn set_tamed(m: &mut Mob, on: bool) {
    set_flag(m, TAME, on);
}
/// `isBred`.
pub fn bred(m: &Mob) -> bool {
    has_flag(m, BRED)
}
pub fn is_eating(m: &Mob) -> bool {
    has_flag(m, EATING)
}
pub fn set_eating(m: &mut Mob, on: bool) {
    set_flag(m, EATING, on);
}
pub fn is_standing(m: &Mob) -> bool {
    has_flag(m, STANDING)
}
fn is_saddled(m: &Mob) -> bool {
    !m.equipment[slot::SADDLE].is_empty()
}

/// `standIfPossible`: up on its hind legs for a second.
pub fn stand_up(m: &mut Mob) {
    if m.t.is_a(base::LLAMA) || matches!(m.ty, ty::CAMEL | ty::CAMEL_HUSK) {
        return; // canPerformRearing
    }
    set_eating(m, false);
    set_flag(m, STANDING, true);
    state_mut(m).stand = 20;
}
pub fn clear_standing(m: &mut Mob) {
    set_flag(m, STANDING, false);
    state_mut(m).stand = 0;
}

/// `canParent`.
pub fn can_parent(m: &Mob) -> bool {
    m.passengers.is_empty() && m.vehicle.is_none() && is_tamed(m) && !m.is_baby() && m.health >= m.max_health() && m.in_love > 0
}

/// `isMobControlled`: a monster's mount that a mob rides does as its rider says.
pub fn mob_controlled(m: &Mob) -> bool {
    matches!(m.ty, ty::ZOMBIE_HORSE | ty::CAMEL_HUSK) && m.controlled_by_mob
}

/// `modifyTemper`.
pub fn modify_temper(m: &mut Mob, by: i32, max: i32) {
    let s = state_mut(m);
    s.temper = (s.temper + by).clamp(0, max);
}

// ----- attributes -----

fn random_health(r: &mut Rng) -> f64 {
    (15.0 + r.int(8) as f32 + r.int(9) as f32) as f64
}
fn random_jump(r: &mut Rng) -> f64 {
    0.4_f32 as f64 + r.double() * 0.2 + r.double() * 0.2 + r.double() * 0.2
}
fn random_speed(r: &mut Rng) -> f64 {
    (0.45_f32 as f64 + r.double() * 0.3 + r.double() * 0.3 + r.double() * 0.3) * 0.25
}

/// A new base value; health above a lower maximum comes down with it.
fn set_attribute(m: &mut Mob, a: u8, v: f64) {
    m.attrs.set_base(a, v);
    if a == attr::MAX_HEALTH {
        let h = m.health;
        m.set_health(h);
    }
}

/// `randomizeAttributes`: every horse is its own.
pub fn randomize(m: &mut Mob) {
    match m.ty {
        ty::HORSE => {
            let (h, s, j) = (random_health(&mut m.rng), random_speed(&mut m.rng), random_jump(&mut m.rng));
            set_attribute(m, attr::MAX_HEALTH, h);
            set_attribute(m, attr::MOVEMENT_SPEED, s);
            set_attribute(m, attr::JUMP_STRENGTH, j);
        }
        ty::SKELETON_HORSE => {
            let j = random_jump(&mut m.rng);
            set_attribute(m, attr::JUMP_STRENGTH, j);
        }
        ty::ZOMBIE_HORSE => {
            let each = 0.06666666666666667;
            let j = 0.5 + m.rng.double() * each + m.rng.double() * each + m.rng.double() * each;
            let s = (9.0 + m.rng.double() + m.rng.double() + m.rng.double()) / 42.16_f32 as f64;
            set_attribute(m, attr::JUMP_STRENGTH, j);
            set_attribute(m, attr::MOVEMENT_SPEED, s);
        }
        _ if m.t.is_a(base::ABSTRACTCHESTEDHORSE) => {
            let h = random_health(&mut m.rng);
            set_attribute(m, attr::MAX_HEALTH, h);
        }
        _ => {}
    }
}

/// `createOffspringAttribute`: around the parents' average, a little better or worse, and
/// folded back into the range where it would leave it.
pub fn offspring_attribute(a: f64, b: f64, (min, max): (f64, f64), r: &mut Rng) -> f64 {
    let (a, b) = (a.clamp(min, max), b.clamp(min, max));
    let margin = 0.15 * (max - min);
    let range = (a - b).abs() + margin * 2.0;
    let quality = (r.double() + r.double() + r.double()) / 3.0 - 0.5;
    let v = (a + b) / 2.0 + range * quality;
    if v > max {
        max - (v - max)
    } else if v < min {
        min + (min - v)
    } else {
        v
    }
}

/// `setOffspringAttributes`.
pub fn inherit(a: &mut Mob, b: Option<&Mob>, child: &mut Mob) {
    for (at, range) in [(attr::MAX_HEALTH, HEALTH_RANGE), (attr::JUMP_STRENGTH, JUMP_RANGE), (attr::MOVEMENT_SPEED, SPEED_RANGE)] {
        let (va, vb) = (a.attrs.base(at), b.unwrap_or(a).attrs.base(at));
        let v = offspring_attribute(va, vb, range, &mut a.rng);
        set_attribute(child, at, v);
    }
}

// ----- sounds -----

/// A horse's own sound by its class, foals of horses with their own voice:
/// "entity.horse.eat" for `Snd::Eat` and so on.
#[derive(Clone, Copy, PartialEq)]
enum Snd {
    Eat,
    Angry,
    Jump,
}

fn sound(m: &Mob, s: Snd) -> &'static str {
    let baby = m.is_baby();
    match (m.ty, s) {
        (ty::HORSE, Snd::Eat) => {
            if baby {
                "entity.baby_horse.eat"
            } else {
                "entity.horse.eat"
            }
        }
        (ty::HORSE, Snd::Angry) => {
            if baby {
                "entity.baby_horse.angry"
            } else {
                "entity.horse.angry"
            }
        }
        (ty::DONKEY, Snd::Eat) => "entity.donkey.eat",
        (ty::DONKEY, Snd::Angry) => "entity.donkey.angry",
        (ty::DONKEY, Snd::Jump) => "entity.donkey.jump",
        (ty::MULE, Snd::Eat) => "entity.mule.eat",
        (ty::MULE, Snd::Angry) => "entity.mule.angry",
        (ty::MULE, Snd::Jump) => "entity.mule.jump",
        (ty::ZOMBIE_HORSE, Snd::Eat) => "entity.zombie_horse.eat",
        (ty::ZOMBIE_HORSE, Snd::Angry) => "entity.zombie_horse.angry",
        (ty::LLAMA | ty::TRADER_LLAMA, Snd::Angry) => "entity.llama.angry",
        (ty::SKELETON_HORSE, Snd::Jump) if m.in_water() => "entity.skeleton_horse.jump_water",
        (_, Snd::Jump) => "entity.horse.jump",
        _ => "",
    }
}

/// `makeMad`: it rears and complains, unless it is up already.
pub fn make_mad(m: &mut Mob, cx: &mut Cx) {
    if is_standing(m) {
        return;
    }
    stand_up(m);
    let java = sound(m, Snd::Angry);
    if !java.is_empty() {
        let (v, p) = (m.b.sound_volume(m), combat::voice_pitch(m));
        combat::mob_sound(m, cx, java, "mad", v, p);
    }
}

/// `AbstractHorse.playStepSound`: hooves, and under a rider the gallop.
fn step_sound(m: &mut Mob, cx: &mut Cx, pos: [i32; 3], on: u16) {
    if registry().info(on).has(crate::data::blocks::flag::LIQUID) {
        return;
    }
    let above = cx.view.block(pos[0], pos[1] + 1, pos[2]);
    let on = if registry().block_of(above).name == "snow" { above } else { on };
    let s = block_sounds(on);
    let (volume, pitch) = s.map_or((1.0, 1.0), |s| (s.volume, s.pitch));
    let wood = "entity.horse.step_wood";
    // Donkeys and mules walk under a rider as they do without one (`canGallop`).
    if !m.passengers.is_empty() && !m.t.is_a(base::ABSTRACTCHESTEDHORSE) {
        let st = state_mut(m);
        st.gallop += 1;
        let n = st.gallop;
        if n > 5 && n % 3 == 0 {
            combat::mob_sound(m, cx, "entity.horse.gallop", "gallop", volume * 0.15, pitch);
            if m.ty == ty::HORSE && m.rng.int(10) == 0 {
                let java = if m.is_baby() { "entity.baby_horse.breathe" } else { "entity.horse.breathe" };
                combat::mob_sound(m, cx, java, "breathe", volume * 0.6, pitch);
            }
        } else if n <= 5 {
            cx.push(super::steps::step(m, wood, volume * 0.15, pitch, on));
        }
        return;
    }
    let java = if s.is_some_and(|s| s.wooden) {
        wood
    } else if m.is_baby() {
        "entity.baby_horse.step"
    } else {
        "entity.horse.step"
    };
    cx.push(super::steps::step(m, java, volume * 0.15, pitch, on));
}

/// `SkeletonHorse.getSwimSound` and `playSwimSound`: it walks on the bottom.
pub fn skeleton_swim(m: &mut Mob, speed: f32) -> (&'static str, f32) {
    if !m.on_ground {
        return ("entity.skeleton_horse.swim", (speed * 25.0).min(0.1));
    }
    if m.passengers.is_empty() {
        return ("entity.skeleton_horse.step_water", 0.3);
    }
    let s = state_mut(m);
    s.gallop += 1;
    let java = match s.gallop {
        n if n > 5 && n % 3 == 0 => "entity.skeleton_horse.gallop_water",
        n if n <= 5 => "entity.skeleton_horse.step_water",
        _ => "entity.skeleton_horse.swim",
    };
    (java, 0.3)
}

// ----- feeding, taming -----

/// `handleEating`'s table: (health, seconds a foal grows, temper).
fn meal(item: &ItemStack) -> (f32, i32, i32) {
    match item.info().name {
        "wheat" => (2.0, 20, 3),
        "sugar" => (1.0, 30, 3),
        "hay_block" => (20.0, 180, 0),
        "apple" | "carrot" => (3.0, 60, 3),
        "red_mushroom" => (3.0, 0, 3),
        "golden_carrot" => (4.0, 60, 5),
        "golden_apple" | "enchanted_golden_apple" => (10.0, 240, 10),
        _ => (0.0, 0, 0),
    }
}

/// `eating`: an open mouth and the sound of it.
fn chew(m: &mut Mob, cx: &mut Cx) {
    state_mut(m).mouth = 1;
    set_flag(m, OPEN_MOUTH, true);
    let java = sound(m, Snd::Eat);
    let pitch = 1.0 + (m.rng.float() - m.rng.float()) * 0.2;
    if !java.is_empty() {
        combat::mob_sound(m, cx, java, "eat", 1.0, pitch);
    }
}

/// `fedFood` with `handleEating`: food heals, makes foals grow, soothes the temper, and the
/// golden kinds make a tame grown horse fall in love.
fn fed(m: &mut Mob, cx: &mut Cx, player: &Ent, item: &ItemStack) -> Interact {
    let (heal, grow, temper) = meal(item);
    let mut used = false;
    if matches!(item.info().name, "golden_carrot" | "golden_apple" | "enchanted_golden_apple") && is_tamed(m) && m.baby_age == 0 && m.in_love <= 0 {
        used = true;
        animal::set_in_love(m, cx, Some(player.uuid));
    }
    if heal > 0.0 && can_heal_naturally(m) {
        heal_naturally(m, heal);
        used = true;
    }
    if m.is_baby() && grow > 0 && !animal::age_locked(m) {
        // (`ageUp` whether `canAgeUp` or not: a zombie foal grows by it as well.)
        animal::age_up(m, grow, false);
        used = true;
    }
    if temper > 0 && (used || !is_tamed(m)) && state(m).map_or(0, |s| s.temper) < MAX_TEMPER {
        modify_temper(m, temper, MAX_TEMPER);
        used = true;
    }
    if !used {
        return Interact::Pass;
    }
    chew(m, cx);
    cx.push(Action::GameEvent { event: GameEvent::Eat, pos: m.pos, by: Some(m.id), state: None });
    Interact::Consume(animal::use_item(item, player))
}

/// `tameWithName`.
pub fn tame_by(m: &mut Mob, cx: &mut Cx, player: &Ent) {
    m.set_owner(Some(player.uuid));
    set_tamed(m, true);
    cx.push(Action::Tamed { id: m.id, player: player.id });
    super::tame::taming_event(m, cx, true);
}

/// `doPlayerRide`.
pub fn take_rider(m: &mut Mob, cx: &mut Cx, player: &Ent) {
    set_eating(m, false);
    clear_standing(m);
    cx.push(Action::Mount { passenger: player.id, vehicle: m.id, force: false });
}

/// `AbstractHorse.mobInteract`: sneaking at a tame one opens its screen, gear goes on, and
/// any other click gets on its back.
pub fn horse_interact(m: &mut Mob, cx: &mut Cx, player: &Ent, item: &ItemStack) -> Interact {
    if !m.passengers.is_empty() || m.is_baby() {
        return animal_interact(m, cx, player, item);
    }
    if is_tamed(m) && player.has(Ent::CROUCHING) {
        cx.push(Action::OpenVehicle { player: player.id, vehicle: m.id });
        return Interact::Success;
    }
    if !item.is_empty() {
        let r = gear::equip_on_target(m, cx, item);
        if r != Interact::Pass {
            return r;
        }
        if m.equipment[slot::BODY].is_empty() && pickup::equippable_in_slot(m, item, slot::BODY) {
            return Interact::Consume(gear::put_on(m, cx, slot::BODY, item));
        }
    }
    let b = m.b;
    if b.takes_riders(m, cx) {
        take_rider(m, cx, player);
    }
    Interact::Success
}

/// `Horse.mobInteract` and `AbstractChestedHorse.mobInteract`: food first (`fed`, each
/// kind's own meals), a wild one is angered by anything else held out to it, and a tame
/// donkey, mule or llama takes a chest.
pub fn mount_interact(m: &mut Mob, cx: &mut Cx, player: &Ent, item: &ItemStack, fed: fn(&mut Mob, &mut Cx, &Ent, &ItemStack) -> Interact) -> Interact {
    let opens = !m.is_baby() && is_tamed(m) && player.has(Ent::CROUCHING);
    let dandelion = m.is_baby() && m.ty != ty::ZOMBIE_HORSE && player.holding(GOLDEN_DANDELION.id());
    if m.passengers.is_empty() && !opens && !dandelion && !item.is_empty() {
        let b = m.b;
        if b.is_food(m, item) {
            return fed(m, cx, player, item);
        }
        if !is_tamed(m) {
            make_mad(m, cx);
            return Interact::Success;
        }
        if m.t.is_a(base::ABSTRACTCHESTEDHORSE) && chest(m).is_none() && CHEST.is(item.id) {
            add_chest(m);
            let java = chest_sound(m.ty);
            let pitch = (m.rng.float() - m.rng.float()) * 0.2 + 1.0;
            combat::mob_sound(m, cx, java, "armor.equip_generic", 1.0, pitch);
            return Interact::Consume(animal::use_item(item, player));
        }
    }
    if dandelion {
        return ageable_interact(m, cx, player, item);
    }
    horse_interact(m, cx, player, item)
}

// ----- goals -----

/// `RunAroundLikeCrazyGoal`: a wild one runs about under its rider and either gives in or
/// throws the rider off.
pub struct RunAround {
    pub speed: f64,
    /// Llamas are easier (30).
    pub max_temper: i32,
    to: [f64; 3],
}

impl RunAround {
    pub fn new(speed: f64, max_temper: i32) -> RunAround {
        RunAround { speed, max_temper, to: [0.0; 3] }
    }
}

impl Goal for RunAround {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if mob_controlled(m) || is_tamed(m) || m.passengers.is_empty() {
            return false;
        }
        match pos::default_pos(m, cx, 5, 4) {
            Some(p) => {
                self.to = p;
                true
            }
            None => false,
        }
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let (to, speed) = (self.to, self.speed);
        nav(m, |n, m| n.move_to(m, cx, to, speed));
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !is_tamed(m) && !m.ai.nav.done() && !m.passengers.is_empty()
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let n = adjusted(self, 50);
        if is_tamed(m) || m.rng.int(n) != 0 {
            return;
        }
        let Some(rider) = m.passengers.first().and_then(|&p| cx.scene.get(p)).cloned() else { return };
        if rider.player {
            let temper = state(m).map_or(0, |s| s.temper);
            if m.rng.int(self.max_temper) < temper {
                tame_by(m, cx, &rider);
                return;
            }
            modify_temper(m, 5, self.max_temper);
        }
        cx.push(Action::Eject { vehicle: m.id });
        make_mad(m, cx);
        super::tame::taming_event(m, cx, false);
    }
    goal_any!();
}

/// `RandomStandGoal`: now and then it rears for no reason.
struct RandomStand {
    next: i32,
}

impl Goal for RandomStand {
    fn flags(&self) -> u8 {
        0
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        self.next += 1;
        if self.next > 0 && m.rng.int(1000) < self.next {
            self.next = -m.b.ambient_sound_interval(m);
            return !m.b.immobile(m) && m.rng.int(10) == 0;
        }
        false
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        false
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        stand_up(m);
        let b = m.b;
        let (java, bedrock) = b.ambient_sound(m);
        combat::mob_sound(m, cx, java, bedrock, 1.0, 1.0);
    }
    fn tick(&mut self, _m: &mut Mob, _cx: &mut Cx) {}
    goal_any!();
}

/// `MountPanicGoal`: no panic while a mob rides it.
struct MountPanic(Panic);

impl Goal for MountPanic {
    fn flags(&self) -> u8 {
        self.0.flags()
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        !mob_controlled(m) && self.0.can_use(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.start(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.tick(m, cx);
    }
    goal_any!();
}

/// `SkeletonTrapGoal`: a player came within ten blocks of a trap. Lightning flashes, and
/// four skeletons sit on four horses.
struct SkeletonTrap;

impl SkeletonTrap {
    /// `createSkeleton`: an iron helmet if it has none, and both its bow and its helmet
    /// enchanted afresh.
    fn skeleton(m: &mut Mob, cx: &mut Cx) -> Mob {
        let mut s = Mob::new(ty::SKELETON, 0, m.pos, SpawnReason::Triggered);
        let b = s.b;
        b.finalize_spawn(&mut s, cx, &mut Group::default());
        s.invulnerable_time = 60;
        s.persistent = true;
        if s.equipment[slot::HEAD].is_empty()
            && let Some(i) = crate::data::items::item_id("iron_helmet")
        {
            s.set_item(slot::HEAD, ItemStack::new(i, 1));
        }
        let local = difficulty::at(cx, m.block_pos());
        for i in [slot::MAINHAND, slot::HEAD] {
            difficulty::enchant_afresh(&mut s, i, &local);
        }
        s
    }
}

impl Goal for SkeletonTrap {
    fn flags(&self) -> u8 {
        0
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        state(m).is_some_and(|s| s.trap) && cx.scene.players().any(|p| p.alive() && !p.has(Ent::SPECTATOR) && p.dist_sqr(m.pos) < 100.0)
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if !state(m).is_some_and(|s| s.trap) {
            return;
        }
        state_mut(m).trap = false;
        set_tamed(m, true);
        m.set_baby_age(0);
        cx.push(Action::Spawn(Spawned(Box::new(lightning::lightning(m.pos, None, true)))));
        let mut rider = Self::skeleton(m, cx);
        rider.jockey = Some(Jockey::Ride(m.id));
        cx.push(Action::Spawn(Spawned(Box::new(rider))));
        for _ in 0..3 {
            let mut h = Mob::new(ty::SKELETON_HORSE, 0, m.pos, SpawnReason::Triggered);
            let b = h.b;
            b.finalize_spawn(&mut h, cx, &mut Group::default());
            h.pos = m.pos;
            h.invulnerable_time = 60;
            h.persistent = true;
            set_tamed(&mut h, true);
            h.set_baby_age(0);
            h.vel[0] += m.rng.triangle(0.0, 1.1485);
            h.vel[2] += m.rng.triangle(0.0, 1.1485);
            h.jockey = Some(Jockey::Carry(Box::new(Self::skeleton(m, cx))));
            cx.push(Action::Spawn(Spawned(Box::new(h))));
        }
    }
    goal_any!();
}

/// The goals every horse has (`AbstractHorse.registerGoals`), without the behaviour goals.
fn common_goals(m: &mut Mob) {
    m.ai.goals.add(1, RunAround::new(1.2, MAX_TEMPER));
    m.ai.goals.add(2, Breed::new(1.0));
    m.ai.goals.add(4, FollowParent::new(1.0));
    m.ai.goals.add(6, RandomStroll::avoiding_water(0.7));
    m.ai.goals.add(7, LookAtPlayer::new(LookTarget::Player, 6.0));
    m.ai.goals.add(8, RandomLookAround::new());
    let next = -m.b.ambient_sound_interval(m);
    m.ai.goals.add(9, RandomStand { next });
}

// ----- the tick -----

/// `AbstractHorse.aiStep` after the animal's own: it heals slowly, grazes, and a foal keeps
/// near a grown horse that has bred.
pub fn ai_step(m: &mut Mob, cx: &mut Cx, grazes: bool) {
    if !m.alive() {
        return;
    }
    if m.rng.int(900) == 0 {
        heal_naturally(m, 1.0);
    }
    if grazes {
        if !is_eating(m) && m.passengers.is_empty() && m.rng.int(300) == 0 {
            let p = m.block_pos();
            if registry().block_of(cx.view.block(p[0], p[1] - 1, p[2])).name == "grass_block" {
                set_eating(m, true);
            }
        }
        if is_eating(m) {
            let s = state_mut(m);
            s.eating += 1;
            if s.eating > 50 {
                s.eating = 0;
                set_eating(m, false);
            }
        }
    }
    // (`followMommy` only plans a path it never walks: the foal follows by its goal.)
}

/// `AbstractHorse.tick`: the mouth shuts, the hind legs tire, and the rearing pose moves on.
pub fn tick(m: &mut Mob) {
    let standing_ends = {
        let s = state_mut(m);
        if s.mouth > 0 {
            s.mouth += 1;
        }
        s.stand > 0 && {
            s.stand -= 1;
            s.stand <= 0
        }
    };
    if state_mut(m).mouth > 30 {
        state_mut(m).mouth = 0;
        set_flag(m, OPEN_MOUTH, false);
    }
    if standing_ends {
        clear_standing(m);
    }
    let standing = is_standing(m);
    let s = state_mut(m);
    s.stand_anim_o = s.stand_anim;
    let a = s.stand_anim;
    if standing {
        s.stand_anim = (a + ((1.0 - a) * 0.4 + 0.05)).min(1.0);
    } else {
        s.slide = false;
        s.stand_anim = (a + ((0.8 * a * a * a - a) * 0.6 - 0.05)).max(0.0);
    }
}

// ----- riding -----

/// `getPlayerJumpPendingScale`.
pub fn pending_scale(amount: i32) -> f32 {
    if amount >= 90 { 1.0 } else { 0.4 + 0.4 * amount as f32 / 90.0 }
}

/// `getRiddenInput`: half as fast sideways, a quarter backwards.
pub fn stick_input(r: &Rider) -> [f64; 3] {
    let [side, ahead] = r.input.stick;
    let ahead = if ahead <= 0.0 { ahead * 0.25 } else { ahead };
    [(side * 0.5) as f64, 0.0, ahead as f64]
}

/// `AbstractHorse.getDismountLocationForPassenger`: beside it on the rider's right hand (its
/// main hand), then on the other side, on the first floor up to a little above its back with
/// room for the rider; else where the horse stands.
pub fn dismount(m: &Mob, v: &dyn BlockView, width: f64, poses: &[(f64, f64, i32)]) -> ([f64; 3], Option<i32>) {
    let bb = m.bb();
    let limit = bb.max[1] + 0.75;
    let dist = (m.width() + width + 1.0e-5_f32 as f64) / 2.0;
    for turn in [90.0, -90.0_f32] {
        // getCollisionHorizontalEscapeVector
        let (dx, dz) = (-sin((m.yaw + turn) * DEG), cos((m.yaw + turn) * DEG));
        let scale = dx.abs().max(dz.abs());
        let (x, z) = (m.pos[0] + dx as f64 * dist / scale as f64, m.pos[2] + dz as f64 * dist / scale as f64);
        for &(w, h, pose) in poses {
            let mut y = bb.min[1].floor() as i32;
            loop {
                let floor = ride::block_floor_height(v, x.floor() as i32, y, z.floor() as i32);
                if y as f64 + floor > limit {
                    break;
                }
                if ride::floor_valid(floor) {
                    let at = [x, y as f64 + floor, z];
                    if !view::has_collision(v, &Aabb::at(at, w, h).inflate(-1.0e-7, -1.0e-7, -1.0e-7)) {
                        return (at, Some(pose));
                    }
                }
                y += 1;
                if y as f64 >= limit {
                    break;
                }
            }
        }
    }
    (m.pos, None)
}

/// What drops with it besides gear (`dropEquipment`): the chest and what is in it.
pub fn drop_chest(m: &mut Mob, cx: &mut Cx) {
    let Some(c) = state_mut(m).chest.take() else { return };
    for s in c.items {
        if !crate::game::enchant_fx::prevents_drop(&s) {
            combat::drop_item(m, cx, s);
        }
    }
    combat::drop_item(m, cx, ItemStack::new(CHEST.id(), 1));
    m.data.set_bool(meta::ABSTRACT_CHESTED_HORSE_ID_CHEST, false);
}

/// `AbstractHorse.addAdditionalSaveData` and `AbstractChestedHorse`'s.
pub fn save(m: &Mob, c: &mut Compound) {
    let bool = |b: bool| Tag::Byte(b as i8);
    c.insert("EatingHaystack", bool(is_eating(m)));
    c.insert("Bred", bool(bred(m)));
    c.insert("Temper", Tag::Int(state(m).map_or(0, |s| s.temper)));
    c.insert("Tame", bool(is_tamed(m)));
    if let Some(owner) = m.owner {
        c.insert("Owner", crate::game::mob::save::uuid_tag(owner));
    }
    if m.t.is_a(base::ABSTRACTCHESTEDHORSE) {
        let chest = chest(m);
        c.insert("ChestedHorse", bool(chest.is_some()));
        if let Some(chest) = chest {
            chest.save(c);
        }
    }
}

/// The same read back (a llama has its strength by then: the size of its chest).
pub fn load(m: &mut Mob, c: &Compound) {
    let flag = |k: &str| c.int(k).unwrap_or(0) != 0;
    set_eating(m, flag("EatingHaystack"));
    set_flag(m, BRED, flag("Bred"));
    state_mut(m).temper = c.int("Temper").unwrap_or(0) as i32;
    set_tamed(m, flag("Tame"));
    m.set_owner(c.get("Owner").and_then(crate::game::mob::save::uuid_of));
    if m.t.is_a(base::ABSTRACTCHESTEDHORSE) {
        let slots = chest_slots(m);
        set_chest(m, flag("ChestedHorse").then_some(slots));
        if let Some(chest) = chest_mut(m) {
            chest.load(c);
        }
    }
}

// ----- the five kinds -----

pub struct Horse;
pub static HORSE: Horse = Horse;

/// The variants of a horse in the order of their ids (`Variant`).
const VARIANTS: [&str; 7] = ["white", "creamy", "chestnut", "brown", "black", "gray", "dark_brown"];
const MARKINGS: i32 = 5;

impl Behavior for Horse {
    fn create(&self, m: &mut Mob) {
        state_mut(m);
    }
    fn goals(&self, m: &mut Mob) {
        common_goals(m);
        match m.ty {
            ty::SKELETON_HORSE => m.ai.goals.add(1, SkeletonTrap),
            ty::ZOMBIE_HORSE => {
                let float = Float::new(m);
                m.ai.goals.add(0, float);
                m.ai.goals.add(3, Tempt::new(1.25, zombie_tempt, false));
            }
            _ => {
                let float = Float::new(m);
                m.ai.goals.add(0, float);
                m.ai.goals.add(1, MountPanic(Panic::new(1.2)));
                m.ai.goals.add(3, Tempt::new(1.25, horse_tempt, false));
            }
        }
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if m.ty == ty::HORSE {
            // `HorseGroupData`: a herd shares its colour, not its markings.
            if !group.started {
                *group = Group { variant: m.rng.int(VARIANTS.len() as i32), ..Group::ageable(true, 0.05) };
            }
            let markings = m.rng.int(MARKINGS);
            m.data.set_int(meta::HORSE_ID_TYPE_VARIANT, group.variant & 255 | markings << 8);
        }
        if m.ty == ty::ZOMBIE_HORSE && m.spawn_reason == SpawnReason::Natural {
            // A zombie with an iron spear comes riding it.
            let mut rider = Mob::new(ty::ZOMBIE, 0, m.pos, SpawnReason::Jockey);
            (rider.yaw, rider.head_yaw, rider.body_yaw) = (m.yaw, m.yaw, m.yaw);
            let b = rider.b;
            b.finalize_spawn(&mut rider, cx, &mut Group::default());
            rider.jockey = None;
            if let Some(spear) = crate::data::items::item_id("iron_spear") {
                rider.set_item(slot::MAINHAND, ItemStack::new(spear, 1));
            }
            m.jockey = Some(Jockey::Carry(Box::new(rider)));
        }
        if !group.started {
            *group = Group::ageable(true, 0.2);
        }
        randomize(m);
        finalize_base(m, cx, group);
    }
    /// `getMaxSpawnClusterSize` is 6 for every horse; the spawner reads its own table.
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        let s = if !m.is_baby() {
            1.0
        } else if m.t.is_a(base::ABSTRACTCHESTEDHORSE) {
            0.5
        } else {
            0.7
        };
        (m.t.width * s, m.t.height * s, m.t.eye * s)
    }

    // ----- riding -----

    fn seat(&self, m: &Mob, _index: usize) -> [f64; 3] {
        let h = m.t.height as f64;
        let p = match (m.is_baby(), m.ty) {
            (false, _) => m.t.passenger[0].map(|v| v as f64),
            (true, ty::HORSE) => [0.0, (h - 0.125) * 0.7, 0.0],
            (true, ty::DONKEY | ty::MULE) => [0.0, (h + 0.03125) * 0.5, -0.3125 * 0.5],
            (true, _) => [0.0, (h - 0.25) * 0.7, 0.0],
        };
        let s = m.scale();
        // The rider leans back with a horse on its hind legs.
        let up = state(m).map_or(0.0, |s| s.stand_anim_o as f64);
        ride::rotate([p[0] * s, (p[1] + 0.15 * up) * s, (p[2] - 0.7 * up) * s], m.yaw)
    }
    fn player_controlled(&self, m: &Mob, _hands: [u16; 2]) -> bool {
        is_saddled(m)
    }
    fn dismount_to(&self, m: &Mob, v: &dyn BlockView, _yaw: f32, width: f64, poses: &[(f64, f64, i32)]) -> Option<([f64; 3], Option<i32>)> {
        Some(dismount(m, v, width, poses))
    }
    fn ridden_input(&self, m: &Mob, r: &Rider) -> [f64; 3] {
        let s = state(m);
        if m.on_ground && is_standing(m) && s.is_none_or(|s| s.pending == 0.0 && !s.slide) {
            return [0.0; 3];
        }
        stick_input(r)
    }
    fn tick_ridden(&self, m: &mut Mob, cx: &mut Cx, r: &Rider, input: [f64; 3]) {
        if !r.input.server {
            if r.input.keys & key::UP == 0 || r.input.keys & key::DOWN != 0 {
                state_mut(m).gallop = 0;
            }
            return;
        }
        if input[2] <= 0.0 {
            state_mut(m).gallop = 0;
        }
        if m.on_ground {
            let amount = std::mem::take(&mut state_mut(m).pending);
            if amount > 0.0 {
                // executeRidersJump
                m.vel[1] = motion::jump_power_of(m, cx, amount) as f64;
                if input[2] > 0.0 {
                    let (s, c) = (sin(m.yaw * DEG), cos(m.yaw * DEG));
                    m.vel[0] += (-0.4 * s * amount) as f64;
                    m.vel[2] += (0.4 * c * amount) as f64;
                }
            }
        }
    }
    fn can_ride_jump(&self, m: &Mob) -> bool {
        is_saddled(m)
    }
    fn ride_jump(&self, m: &mut Mob, cx: &mut Cx, _scale: i32) {
        state_mut(m).slide = true;
        stand_up(m);
        combat::mob_sound(m, cx, sound(m, Snd::Jump), "jump", 0.4, 1.0);
    }
    fn rider_jumps(&self, m: &mut Mob, scale: i32) {
        if is_saddled(m) {
            state_mut(m).slide = true;
            stand_up(m);
            state_mut(m).pending = pending_scale(scale);
        }
    }

    // ----- movement -----

    fn pushable(&self, m: &Mob) -> bool {
        m.passengers.is_empty()
    }
    fn climbing(&self, _m: &Mob) -> Option<bool> {
        Some(false)
    }
    fn immobile(&self, m: &Mob) -> bool {
        (m.health <= 0.0 && !m.passengers.is_empty() && is_saddled(m)) || is_eating(m) || is_standing(m)
    }
    fn water_slow_down(&self, m: &Mob) -> f32 {
        if m.ty == ty::SKELETON_HORSE { 0.96 } else { 0.8 }
    }
    fn step_sound(&self, m: &mut Mob, cx: &mut Cx, pos: [i32; 3], state: u16) {
        step_sound(m, cx, pos, state);
    }
    fn cause_fall_damage(&self, m: &mut Mob, cx: &mut Cx, fd: f64, modifier: f32, kind: DamageKind) -> bool {
        fall(m, cx, fd, modifier, kind);
        true
    }

    // ----- sounds -----

    fn sound_volume(&self, _m: &Mob) -> f32 {
        0.8
    }
    fn ambient_sound_interval(&self, _m: &Mob) -> i32 {
        400
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        let java = match m.ty {
            ty::HORSE if m.is_baby() => "entity.baby_horse.ambient",
            ty::HORSE => "entity.horse.ambient",
            ty::DONKEY => "entity.donkey.ambient",
            ty::MULE => "entity.mule.ambient",
            ty::SKELETON_HORSE if m.water.eyes => "entity.skeleton_horse.ambient_water",
            ty::SKELETON_HORSE => "entity.skeleton_horse.ambient",
            _ => "entity.zombie_horse.ambient",
        };
        (java, "ambient")
    }
    fn hurt_sound(&self, m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        let java = match m.ty {
            ty::HORSE if m.is_baby() => "entity.baby_horse.hurt",
            ty::HORSE => "entity.horse.hurt",
            ty::DONKEY => "entity.donkey.hurt",
            ty::MULE => "entity.mule.hurt",
            ty::SKELETON_HORSE => "entity.skeleton_horse.hurt",
            _ => "entity.zombie_horse.hurt",
        };
        (java, "hurt")
    }
    fn death_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        let java = match m.ty {
            ty::HORSE if m.is_baby() => "entity.baby_horse.death",
            ty::HORSE => "entity.horse.death",
            ty::DONKEY => "entity.donkey.death",
            ty::MULE => "entity.mule.death",
            ty::SKELETON_HORSE => "entity.skeleton_horse.death",
            _ => "entity.zombie_horse.death",
        };
        (java, "death")
    }

    // ----- damage and gear -----

    fn after_hurt(&self, m: &mut Mob, _cx: &mut Cx, _d: &Damage, _amount: f32) {
        if m.rng.int(3) == 0 {
            stand_up(m);
        }
    }
    fn drop_belongings(&self, m: &mut Mob, cx: &mut Cx) {
        drop_chest(m, cx);
    }
    fn can_use_slot(&self, m: &Mob, s: usize) -> bool {
        s != slot::SADDLE || !m.t.is_a(base::ABSTRACTCHESTEDHORSE) || (m.alive() && !m.is_baby() && is_tamed(m))
    }
    fn sun_protection_slot(&self, m: &Mob) -> usize {
        if m.ty == ty::ZOMBIE_HORSE { slot::BODY } else { slot::HEAD }
    }
    fn remove_when_far_away(&self, m: &Mob, _dist_sqr: f64) -> bool {
        m.ty == ty::ZOMBIE_HORSE
    }
    fn leash_pulled(&self, m: &mut Mob, _cx: &mut Cx) {
        set_eating(m, false);
    }

    // ----- ticking -----

    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        ai_step(m, cx, true);
        if m.ty == ty::SKELETON_HORSE && !m.persistent && state(m).is_some_and(|s| s.trap) {
            let s = state_mut(m);
            s.trap_time += 1;
            if s.trap_time > TRAP_LIFE {
                m.removed = true;
            }
        }
    }
    fn tick(&self, m: &mut Mob, _cx: &mut Cx) {
        tick(m);
    }

    // ----- players and foals -----

    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if m.ty == ty::SKELETON_HORSE {
            return if is_tamed(m) { horse_interact(m, cx, player, item) } else { Interact::Pass };
        }
        if m.ty == ty::ZOMBIE_HORSE {
            m.persistent = true;
        }
        mount_interact(m, cx, player, item, fed)
    }
    fn is_food(&self, m: &Mob, item: &ItemStack) -> bool {
        if m.ty == ty::ZOMBIE_HORSE { ZOMBIE_FOOD.has(item.id) } else { HORSE_FOOD.has(item.id) }
    }
    fn can_fall_in_love(&self, m: &Mob) -> bool {
        m.ty != ty::ZOMBIE_HORSE && m.in_love <= 0
    }
    /// Horses and donkeys mate with each other; mules, skeleton and zombie horses with none.
    fn can_mate(&self, m: &Mob, partner: &Ent) -> bool {
        let pair = |t: u16| t == ty::HORSE || t == ty::DONKEY;
        partner.id != m.id && pair(m.ty) && pair(partner.ty) && can_parent(m) && partner.has(Ent::CAN_PARENT)
    }
    fn offspring(&self, a: &mut Mob, b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        let other = b.map_or(a.ty, |b| b.ty);
        let kind = match (a.ty, other) {
            (ty::HORSE, ty::DONKEY) | (ty::DONKEY, ty::HORSE) => ty::MULE,
            (t, _) => t,
        };
        let mut c = Mob::new(kind, 0, a.pos, SpawnReason::Breeding);
        if a.ty == ty::HORSE && kind == ty::HORSE {
            let mine = a.data.int(meta::HORSE_ID_TYPE_VARIANT);
            let theirs = b.map_or(mine, |b| b.data.int(meta::HORSE_ID_TYPE_VARIANT));
            let colour = match a.rng.int(9) {
                0..=3 => mine & 255,
                4..=7 => theirs & 255,
                _ => a.rng.int(VARIANTS.len() as i32),
            };
            let markings = match a.rng.int(5) {
                0..=1 => mine >> 8 & 255,
                2..=3 => theirs >> 8 & 255,
                _ => a.rng.int(MARKINGS),
            };
            c.data.set_int(meta::HORSE_ID_TYPE_VARIANT, colour | markings << 8);
        }
        if a.ty == ty::HORSE || a.ty == ty::DONKEY {
            inherit(a, b, &mut c);
        }
        Some(c)
    }
    fn loot_this(&self, m: &Mob, t: &mut This) {
        if m.ty == ty::HORSE {
            let v = m.data.int(meta::HORSE_ID_TYPE_VARIANT) & 255;
            t.components.push(("horse/variant".to_string(), VARIANTS[v as usize % VARIANTS.len()].to_string()));
        }
    }

    // ----- saving -----

    fn save(&self, m: &Mob, c: &mut Compound) {
        save(m, c);
        if m.ty == ty::HORSE {
            c.insert("Variant", Tag::Int(m.data.int(meta::HORSE_ID_TYPE_VARIANT)));
        }
        if let (ty::SKELETON_HORSE, Some(s)) = (m.ty, state(m)) {
            c.insert("SkeletonTrap", Tag::Byte(s.trap as i8));
            c.insert("SkeletonTrapTime", Tag::Int(s.trap_time));
        }
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        load(m, c);
        if m.ty == ty::HORSE {
            m.data.set_int(meta::HORSE_ID_TYPE_VARIANT, c.int("Variant").unwrap_or(0) as i32);
        }
        if m.ty == ty::SKELETON_HORSE {
            let s = state_mut(m);
            s.trap = c.int("SkeletonTrap").unwrap_or(0) != 0;
            s.trap_time = c.int("SkeletonTrapTime").unwrap_or(0) as i32;
        }
    }
}

/// `AbstractHorse.causeFallDamage`: a landing is heard from a block up; the rider shares a
/// fall that hurts.
pub fn fall(m: &mut Mob, cx: &mut Cx, fd: f64, modifier: f32, kind: DamageKind) {
    if fd > 1.0 {
        let java = if m.is_baby() { "entity.baby_horse.land" } else { "entity.horse.land" };
        // Mojang's Bedrock server has none for camels.
        let bedrock = if matches!(m.ty, ty::CAMEL | ty::CAMEL_HUSK) { "" } else { "land" };
        combat::mob_sound(m, cx, java, bedrock, 0.4, 1.0);
    }
    let dmg = motion::fall_damage(m, fd, modifier);
    if dmg > 0 {
        combat::hurt(m, cx, Damage::of(kind), dmg as f32);
        motion::propagate_fall(m, cx, fd, modifier, kind);
        motion::block_fall_sound(m, cx);
    }
}
