//! Piglins (vanilla `Piglin`, `PiglinAi`).
//!
//! A piglin loves gold. It thinks with a brain (see `brain`), one activity at a time:
//!
//! - admiring: it walks to gold it sees lying about, holds it in its off hand and looks at
//!   it for six seconds. A gold ingot is then bartered: something from the
//!   `gameplay/piglin_bartering` loot table is thrown to the nearest player it sees. Other
//!   gold it keeps: worn, held, or put in its inventory of eight stacks;
//! - fighting: grown piglins attack players who wear no gold armour, wither skeletons and
//!   withers, and whoever makes them angry (see `piglin_base`). One with a crossbow keeps
//!   its distance and shoots, the others strike once a second;
//! - avoiding: it flees zombified piglins and zoglins, a baby flees wither skeletons and
//!   whoever hurts it, and a hunting party flees hoglins that outnumber it;
//! - celebrating: when what it fought lies dead it walks there, and after a hoglin hunt it
//!   sometimes dances;
//! - riding: a baby now and then rides a baby hoglin for a while, up to three piglins high;
//! - idle: it looks around, strolls, walks up to other piglins, keeps away from soul fire
//!   and the like, and now and then a grown one starts a hoglin hunt.
//!
//! Outside the Nether it turns into a zombified piglin after fifteen seconds.
//!
//! With a spear in hand it charges (`brain/spear.rs`) instead of striking.

use super::super::brain::{self, Activity, Brain, Mem, Status, Val, sense, tasks};
use super::super::goals::{self, manhattan_find, pos};
use super::super::scene::Ent;
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::{attr, id as ty, meta};
use super::super::{Action, Cx, Damage, Mob, SpawnReason, combat, crossbow, difficulty, pickup, ride, slot};
use super::animal::{BlockTag, ItemTag};
use super::{Behavior, Interact, Kind, piglin_base};
use crate::data::blocks::registry;
use crate::game::ItemStack;
use crate::nbt::{Compound, Tag};
use Status::{Absent, Present, Registered};

pub struct Piglin;

pub static PIGLIN: Piglin = Piglin;

static LOVED: ItemTag = ItemTag::new("piglin_loved");
static FOOD: ItemTag = ItemTag::new("piglin_food");
static REPELLENT_ITEMS: ItemTag = ItemTag::new("piglin_repellents");
static IGNORED_BY_BABIES: ItemTag = ItemTag::new("ignored_by_piglin_babies");
static SAFE_ARMOR: ItemTag = ItemTag::new("piglin_safe_armor");
static PREFERRED_WEAPONS: ItemTag = ItemTag::new("piglin_preferred_weapons");
static REPELLENTS: BlockTag = BlockTag::new("piglin_repellents");
static GUARDED: BlockTag = BlockTag::new("guarded_by_piglins");

const BABY_SPEED: &str = "minecraft:baby";

/// `ADMIRE_DURATION`.
const ADMIRE_DURATION: i64 = 119;

/// A piglin's own state.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub base: piglin_base::Base,
    /// "Inventory": what it has picked up and neither wears nor holds.
    pub inventory: [ItemStack; 8],
    /// "CannotHunt": it never starts a hoglin hunt.
    pub cannot_hunt: bool,
    /// Whether it is within 12 blocks of what it flees, as of its last AI tick (for the
    /// sound it makes).
    pub near_avoid_target: bool,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Piglin(_)) {
        m.kind = Kind::Piglin(Box::default());
    }
    match &mut m.kind {
        Kind::Piglin(s) => s,
        _ => unreachable!(),
    }
}

fn state(m: &Mob) -> Option<&State> {
    match &m.kind {
        Kind::Piglin(s) => Some(s),
        _ => None,
    }
}

/// `Piglin.setBaby`: the data flag, and a baby is a fifth faster.
pub fn set_baby(m: &mut Mob, baby: bool) {
    m.baby_age = if baby { -1 } else { 0 };
    m.data.set_bool(meta::PIGLIN_BABY, baby);
    m.attrs.remove_modifier(attr::MOVEMENT_SPEED, BABY_SPEED);
    if baby {
        m.attrs.set_transient(attr::MOVEMENT_SPEED, BABY_SPEED, 0.2_f32 as f64, 1);
    }
}

pub fn is_dancing(m: &Mob) -> bool {
    m.data.bool(meta::PIGLIN_IS_DANCING)
}

// ----- the inventory (`SimpleContainer`) -----

/// `canAddItem`: an empty slot, or a stack of the same thing with room.
fn can_add_to_inventory(m: &Mob, item: &ItemStack) -> bool {
    state(m).is_none_or(|s| s.inventory.iter().any(|t| t.is_empty() || (t.stacks_with(item) && t.count < t.max_stack())))
}

/// `addItem`: onto stacks of the same thing first, then into the first empty slot. Returns
/// what did not fit.
fn add_to_inventory(m: &mut Mob, mut item: ItemStack) -> ItemStack {
    if item.is_empty() {
        return ItemStack::EMPTY;
    }
    let inv = &mut st(m).inventory;
    for t in inv.iter_mut() {
        if !t.is_empty() && t.stacks_with(&item) {
            let moved = item.count.min(t.max_stack().saturating_sub(t.count));
            t.count += moved;
            item.shrink(moved);
            if item.is_empty() {
                return ItemStack::EMPTY;
            }
        }
    }
    for t in inv.iter_mut() {
        if t.is_empty() {
            *t = std::mem::take(&mut item);
            return ItemStack::EMPTY;
        }
    }
    item
}

/// `removeAllItems`.
fn take_inventory(m: &mut Mob) -> Vec<ItemStack> {
    st(m).inventory.iter_mut().map(std::mem::take).filter(|s| !s.is_empty()).collect()
}

/// What the inventory holds (for tests and commands).
pub fn inventory(m: &Mob) -> Vec<ItemStack> {
    state(m).map(|s| s.inventory.iter().filter(|s| !s.is_empty()).cloned().collect()).unwrap_or_default()
}

// ----- PiglinAi: what it thinks of items -----

/// `isLovedItem`.
pub fn is_loved(item: &ItemStack) -> bool {
    !item.is_empty() && LOVED.has(item.id)
}

/// `isBarterCurrency`: a gold ingot.
fn is_barter_currency(item: &ItemStack) -> bool {
    !item.is_empty() && item.info().name == "gold_ingot"
}

fn is_food(item: &ItemStack) -> bool {
    !item.is_empty() && FOOD.has(item.id)
}

fn is_admiring_item(m: &Mob) -> bool {
    m.ai.mind.has(Mem::AdmiringItem)
}

fn is_admiring_disabled(m: &Mob) -> bool {
    m.ai.mind.has(Mem::AdmiringDisabled)
}

fn has_eaten_recently(m: &Mob) -> bool {
    m.ai.mind.has(Mem::AteRecently)
}

fn is_not_holding_loved_item_in_off_hand(m: &Mob) -> bool {
    !is_loved(&m.equipment[slot::OFFHAND])
}

/// `admireGoldItem`: six seconds of looking at it.
fn admire_gold_item(m: &mut Mob) {
    m.ai.mind.set_for(Mem::AdmiringItem, Val::Bool(true), ADMIRE_DURATION);
}

/// `stopWalking`.
fn stop_walking(m: &mut Mob) {
    m.ai.mind.erase(Mem::WalkTarget);
    goals::nav_of(m).stop();
}

/// `Piglin.canReplaceCurrentItem(newItem)`: whether the item beats what the slot it is made
/// for holds.
fn can_replace_current(m: &Mob, item: &ItemStack) -> bool {
    let s = pickup::slot_for_item(m, item);
    m.b.can_replace_current_item(m, item, &m.equipment[s], s)
}

/// `PiglinAi.wantsToPickup`.
fn wants_to_pickup(m: &Mob, item: &ItemStack) -> bool {
    if m.is_baby() && IGNORED_BY_BABIES.has(item.id) {
        return false;
    }
    if REPELLENT_ITEMS.has(item.id) {
        return false;
    }
    if is_admiring_disabled(m) && m.ai.mind.has(Mem::AttackTarget) {
        return false;
    }
    if is_barter_currency(item) {
        return is_not_holding_loved_item_in_off_hand(m);
    }
    let has_space = can_add_to_inventory(m, item);
    if item.info().name == "gold_nugget" {
        has_space
    } else if is_food(item) {
        !has_eaten_recently(m) && has_space
    } else if !is_loved(item) {
        can_replace_current(m, item)
    } else {
        is_not_holding_loved_item_in_off_hand(m) && has_space
    }
}

/// `Piglin.holdInOffHand`: it always drops again; anything but an ingot makes the piglin
/// stay for good.
fn set_off_hand(m: &mut Mob, cx: &mut Cx, item: ItemStack) {
    let currency = is_barter_currency(&item);
    pickup::set_slot_and_drop_when_killed(m, cx, slot::OFFHAND, item);
    if !currency {
        m.persistent = true;
    }
}

/// `PiglinAi.holdInOffhand`: what the off hand held falls to the ground.
fn hold_in_off_hand(m: &mut Mob, cx: &mut Cx, item: ItemStack) {
    let held = m.equipment[slot::OFFHAND].clone();
    if !held.is_empty() {
        combat::drop_item(m, cx, held);
    }
    set_off_hand(m, cx, item);
}

/// `Piglin.holdInMainHand`.
fn hold_in_main_hand(m: &mut Mob, cx: &mut Cx, item: ItemStack) {
    pickup::set_slot_and_drop_when_killed(m, cx, slot::MAINHAND, item);
    m.persistent = true;
}

/// `BehaviorUtils.throwItem`.
fn throw_item(m: &Mob, cx: &mut Cx, stack: ItemStack, target: [f64; 3]) {
    super::super::brain::tasks::throw_item(m, cx, stack, target);
}

/// `throwItemsTowardPos`: the off-hand arm swings and the items fly a block above the spot.
fn throw_items_toward(m: &Mob, cx: &mut Cx, items: Vec<ItemStack>, target: [f64; 3]) {
    cx.push(Action::Swing { id: m.id, offhand: true });
    for stack in items {
        throw_item(m, cx, stack, [target[0], target[1] + 1.0, target[2]]);
    }
}

/// `getRandomNearbyPos`: somewhere on land within 4 blocks, else where it stands.
fn random_nearby_pos(m: &mut Mob, cx: &Cx) -> [f64; 3] {
    pos::land_pos(m, cx, 4, 2).unwrap_or(m.pos)
}

/// `throwItems`: to the nearest player it sees, else to a random spot near it.
fn throw_items(m: &mut Mob, cx: &mut Cx, items: Vec<ItemStack>) {
    let target = match m.ai.mind.entity(Mem::NearestVisiblePlayer).and_then(|id| cx.scene.get(id)) {
        Some(p) => p.pos,
        None => random_nearby_pos(m, cx),
    };
    throw_items_toward(m, cx, items, target);
}

/// `putInInventory`: what does not fit is thrown aside. (The off-hand arm swings either
/// way, as in vanilla, which throws an empty stack when everything fitted.)
fn put_in_inventory(m: &mut Mob, cx: &mut Cx, item: ItemStack) {
    let left = add_to_inventory(m, item);
    let target = if left.is_empty() { m.pos } else { random_nearby_pos(m, cx) };
    throw_items_toward(m, cx, vec![left], target);
}

/// `getBarterResponseItems`: a roll of the bartering loot table.
fn barter_response(m: &Mob, cx: &Cx) -> Vec<ItemStack> {
    let this = crate::game::loot::This { on_fire: m.on_fire(), entity_type: Some(m.ty), ..Default::default() };
    let ctx = crate::game::loot::Ctx { origin: Some(m.pos), this: Some(&this), random: cx.scene.loot_dice(0), ..Default::default() };
    crate::game::loot::roll("gameplay/piglin_bartering", &ctx)
}

/// `stopHoldingOffHandItem`: a grown piglin barters an ingot (if it may) and keeps anything
/// else; a baby keeps what it held, in its main hand if nowhere else.
fn stop_holding_off_hand_item(m: &mut Mob, cx: &mut Cx, bartering: bool) {
    let item = m.equipment[slot::OFFHAND].clone();
    pickup::set_slot(m, cx, slot::OFFHAND, ItemStack::EMPTY);
    if !m.is_baby() {
        let currency = is_barter_currency(&item);
        if bartering && currency {
            let items = barter_response(m, cx);
            throw_items(m, cx, items);
        } else if !currency {
            let equipped = !pickup::equip_item_if_possible(m, cx, item.clone()).is_empty();
            if !equipped {
                put_in_inventory(m, cx, item);
            }
        }
    } else {
        let equipped = !pickup::equip_item_if_possible(m, cx, item.clone()).is_empty();
        if !equipped {
            let main = m.equipment[slot::MAINHAND].clone();
            if is_loved(&main) {
                put_in_inventory(m, cx, main);
            } else {
                throw_items(m, cx, vec![main]);
            }
            hold_in_main_hand(m, cx, item);
        }
    }
}

/// `cancelAdmiring`: what it was admiring falls to the ground.
fn cancel_admiring(m: &mut Mob, cx: &mut Cx) {
    if is_admiring_item(m) && !m.equipment[slot::OFFHAND].is_empty() {
        let held = m.equipment[slot::OFFHAND].clone();
        combat::drop_item(m, cx, held);
        pickup::set_slot(m, cx, slot::OFFHAND, ItemStack::EMPTY);
    }
}

/// `PiglinAi.pickUpItem`: gold nuggets are taken as a stack, anything else one at a time.
/// Gold is admired, food eaten (once in ten seconds), the rest worn, held or stowed.
fn pick_up(m: &mut Mob, cx: &mut Cx, stack: &mut ItemStack) {
    stop_walking(m);
    let taken = if stack.info().name == "gold_nugget" { std::mem::take(stack) } else { stack.split(1) };
    if is_loved(&taken) {
        m.ai.mind.erase(Mem::TimeTryingToReachAdmireItem);
        hold_in_off_hand(m, cx, taken);
        admire_gold_item(m);
    } else if is_food(&taken) && !has_eaten_recently(m) {
        // `eat`.
        m.ai.mind.set_for(Mem::AteRecently, Val::Bool(true), 200);
    } else {
        let equipped = !pickup::equip_item_if_possible(m, cx, taken.clone()).is_empty();
        if !equipped {
            put_in_inventory(m, cx, taken);
        }
    }
}

/// `canAdmire`: a grown piglin that is neither admiring nor put off it takes an ingot.
pub fn can_admire(m: &Mob, item: &ItemStack) -> bool {
    !is_admiring_disabled(m) && !is_admiring_item(m) && !m.is_baby() && is_barter_currency(item)
}

// ----- PiglinAi: friends and foes -----

/// `isPlayerHoldingLovedItem`.
fn is_player_holding_loved_item(e: &Ent) -> bool {
    e.player && e.hands.iter().any(|&h| h != 0 && LOVED.has(h))
}

/// `isWearingSafeArmor`: a piece of gold armour.
fn is_wearing_safe_armor(e: &Ent) -> bool {
    e.armor.iter().any(|&a| a != 0 && SAFE_ARMOR.has(a))
}

/// `isZombified`.
fn is_zombified(e: &Ent) -> bool {
    e.ty == ty::ZOMBIFIED_PIGLIN || e.ty == ty::ZOGLIN
}

fn is_player(e: &Ent) -> bool {
    e.player
}

fn is_piglin(e: &Ent) -> bool {
    e.ty == ty::PIGLIN
}

fn is_adult(m: &Mob, _cx: &Cx) -> bool {
    !m.is_baby()
}

fn has_crossbow(m: &Mob) -> bool {
    crossbow::hand(m).is_some()
}

fn sees_player_holding_loved_item(m: &Mob) -> bool {
    m.ai.mind.has(Mem::NearestPlayerHoldingWantedItem)
}

fn near_repellent(m: &Mob) -> bool {
    m.ai.mind.has(Mem::NearestRepellent)
}

/// `isNearZombified`: a zombified piglin or zoglin in sight within 6 blocks.
fn is_near_zombified(m: &Mob, cx: &Cx) -> bool {
    m.ai.mind.entity(Mem::NearestVisibleZombified).and_then(|id| cx.scene.get(id)).is_some_and(|z| m.dist_sqr(z.pos) < 36.0)
}

/// `isNearAvoidTarget`: within 12 blocks of what it flees.
fn is_near_avoid_target(m: &Mob, cx: &Cx) -> bool {
    m.ai.mind.entity(Mem::AvoidTarget).and_then(|id| cx.scene.get(id)).is_some_and(|a| m.dist_sqr(a.pos) < 144.0)
}

/// `hoglinsOutnumberPiglins`: more grown hoglins in sight than grown piglins, itself
/// counted.
fn hoglins_outnumber_piglins(m: &Mob) -> bool {
    let piglins = m.ai.mind.int(Mem::VisibleAdultPiglinCount).unwrap_or(0) + 1;
    let hoglins = m.ai.mind.int(Mem::VisibleAdultHoglinCount).unwrap_or(0);
    hoglins > piglins
}

/// `dontKillAnyMoreHoglinsForAWhile`: 30 to 120 seconds without a hunt.
fn dont_kill_any_more_hoglins_for_a_while(m: &mut Mob) {
    let ttl = m.rng.range(600, 2400) as i64;
    m.ai.mind.set_for(Mem::HuntedRecently, Val::Bool(true), ttl);
}

/// What a piglin does when a hunter near it says the hunt is on (`StartHuntingHoglin`).
fn told_hunt_is_on(m: &mut Mob, _cx: &mut Cx, _about: i32) {
    dont_kill_any_more_hoglins_for_a_while(m);
}

/// `setAvoidTargetAndDontHuntForAWhile`: flee it for 5 to 20 seconds.
fn set_avoid_target_and_dont_hunt(m: &mut Mob, target: i32) {
    let mind = &mut m.ai.mind;
    mind.erase(Mem::AngryAt);
    mind.erase(Mem::AttackTarget);
    mind.erase(Mem::WalkTarget);
    let ttl = m.rng.range(100, 400) as i64;
    m.ai.mind.set_for(Mem::AvoidTarget, Val::Entity(target), ttl);
    dont_kill_any_more_hoglins_for_a_while(m);
}

/// `retreatFromNearestTarget`, what a piglin does when one it sees calls the retreat
/// (`broadcastRetreat`): flee the nearest of what it flees, what it fights and `about`.
fn retreat_from_nearest_target(m: &mut Mob, cx: &mut Cx, about: i32) {
    if m.ty != ty::PIGLIN {
        return;
    }
    let nearest = tasks::nearest_target(m, cx, Mem::AvoidTarget, about);
    let nearest = tasks::nearest_target(m, cx, Mem::AttackTarget, nearest);
    set_avoid_target_and_dont_hunt(m, nearest);
}

/// `broadcastRetreat`: every grown piglin it sees hears it once all mobs have had their
/// turn this tick.
fn broadcast_retreat(m: &Mob, cx: &mut Cx, target: i32) {
    for &id in m.ai.mind.entities(Mem::NearestVisibleAdultPiglins) {
        cx.push(Action::Tell { id, about: target, f: retreat_from_nearest_target });
    }
}

/// `findNearestValidAttackTarget`: nobody while a zombified one is near; else the one it is
/// angry at (seen or not), with universal anger the nearest player it may attack, a wither
/// skeleton or wither, or the nearest player without gold armour.
fn find_target(m: &mut Mob, cx: &Cx) -> Option<i32> {
    if is_near_zombified(m, cx) {
        return None;
    }
    if let Some(t) = piglin_base::anger_target(m, cx) {
        if sense::attackable_unseen(m, cx, t) {
            return Some(t.id);
        }
    }
    if m.ai.mind.has(Mem::UniversalAnger) {
        if let Some(p) = m.ai.mind.entity(Mem::NearestVisibleAttackablePlayer) {
            return Some(p);
        }
    }
    if let Some(n) = m.ai.mind.entity(Mem::NearestVisibleNemesis) {
        return Some(n);
    }
    let p = m.ai.mind.entity(Mem::NearestTargetablePlayerNotWearingGold).and_then(|id| cx.scene.get(id))?;
    sense::attackable(m, cx, p).then_some(p.id)
}

/// `isNearestValidAttackTarget`.
fn is_nearest_valid_target(m: &mut Mob, cx: &Cx, target: &Ent) -> bool {
    find_target(m, cx) == Some(target.id)
}

/// The first `nextFloat()` of a Java `Random` made with this seed.
fn java_first_float(seed: u64) -> f32 {
    const MASK: u64 = (1 << 48) - 1;
    let seed = (seed ^ 0x5DEECE66D) & MASK;
    let seed = seed.wrapping_mul(0x5DEECE66D).wrapping_add(0xB) & MASK;
    ((seed >> 24) as i32 as f32) * 5.9604645e-8
}

/// `wantsToDance`: one hoglin kill in ten, by a roll every piglin there makes the same way
/// (vanilla seeds a Java `Random` with the game time).
fn wants_to_dance(_m: &Mob, cx: &Cx, killed: &Ent) -> bool {
    killed.ty == ty::HOGLIN && java_first_float(cx.tick) < 0.1
}

/// `wantsToStopRiding`: the mount grew up or died, either was hurt, or it is a piglin that
/// rides nothing itself.
fn wants_to_stop_riding(m: &Mob, _cx: &Cx, vehicle: &Ent) -> bool {
    if !vehicle.living() || vehicle.player {
        return false;
    }
    !vehicle.has(Ent::BABY)
        || !vehicle.alive()
        || m.ai.mind.has(Mem::HurtBy)
        || vehicle.has(Ent::HURT_RECENTLY)
        || (vehicle.ty == ty::PIGLIN && vehicle.vehicle.is_none())
}

/// `wantsToStopFleeing`: hoglins no longer outnumber the piglins, or the zombified one is
/// no longer the nearest in sight.
fn wants_to_stop_fleeing(m: &Mob, cx: &Cx) -> bool {
    let Some(id) = m.ai.mind.entity(Mem::AvoidTarget) else { return true };
    let Some(avoided) = cx.scene.get(id) else { return false };
    if avoided.ty == ty::HOGLIN {
        !hoglins_outnumber_piglins(m)
    } else if is_zombified(avoided) {
        m.ai.mind.entity(Mem::NearestVisibleZombified) != Some(id)
    } else {
        false
    }
}

/// `isBabyRidingBaby`: a baby on a baby piglin or baby hoglin.
fn is_baby_riding_baby(m: &Mob, cx: &Cx) -> bool {
    m.is_baby() && m.vehicle.and_then(|id| cx.scene.get(id)).is_some_and(|v| (v.ty == ty::PIGLIN || v.ty == ty::HOGLIN) && v.has(Ent::BABY))
}

/// `PiglinAi.wasHurtBy` (anything living but a piglin): what it admired is kept or
/// dropped, the party is over, a player's hit puts it off gold for twenty seconds; a baby
/// runs and tells the grown ones, a piglin hit by a hoglin while outnumbered calls the
/// retreat, and any other strikes back with the piglins near it.
fn was_hurt_by(m: &mut Mob, cx: &mut Cx, attacker: &Ent) {
    if attacker.ty == ty::PIGLIN {
        return;
    }
    if !m.equipment[slot::OFFHAND].is_empty() {
        stop_holding_off_hand_item(m, cx, false);
    }
    let mind = &mut m.ai.mind;
    mind.erase(Mem::CelebrateLocation);
    mind.erase(Mem::Dancing);
    mind.erase(Mem::AdmiringItem);
    if attacker.player {
        mind.set_for(Mem::AdmiringDisabled, Val::Bool(true), 400);
    }
    if mind.entity(Mem::AvoidTarget).and_then(|id| cx.scene.get(id)).is_some_and(|a| a.ty != attacker.ty) {
        mind.erase(Mem::AvoidTarget);
    }
    if m.is_baby() {
        m.ai.mind.set_for(Mem::AvoidTarget, Val::Entity(attacker.id), 100);
        if sense::attackable_unseen(m, cx, attacker) {
            piglin_base::broadcast_anger_target(m, cx, attacker);
        }
    } else if attacker.ty == ty::HOGLIN && hoglins_outnumber_piglins(m) {
        set_avoid_target_and_dont_hunt(m, attacker.id);
        broadcast_retreat(m, cx, attacker.id);
    } else {
        piglin_base::maybe_retaliate(m, cx, attacker);
    }
}

/// A block piglins guard (`#guarded_by_piglins`: gold, chests, barrels, shulker boxes), by
/// its block index.
pub fn guards(block: u16) -> bool {
    GUARDED.has(block)
}

/// What `PiglinAi.angerNearbyPiglins` does to one piglin: an idle one (that sees the
/// player, when that matters) is angry at the player, or with the universal_anger rule at
/// the nearest player it sees and may attack.
pub fn angered_by(m: &mut Mob, cx: &mut Cx, player: &Ent, only_if_seen: bool) {
    if !m.ai.mind.is_active(Activity::Idle) || (only_if_seen && !tasks::can_see(m, cx, player.id)) {
        return;
    }
    let nearest = if cx.universal_anger { m.ai.mind.entity(Mem::NearestVisibleAttackablePlayer).and_then(|id| cx.scene.get(id)) } else { None };
    piglin_base::set_anger_target(m, cx, nearest.unwrap_or(player));
}

/// `getSoundForCurrentActivity`.
fn sound_for_activity(m: &Mob) -> (&'static str, &'static str) {
    const RETREAT: (&str, &str) = ("entity.piglin.retreat", "retreat");
    let s = state(m);
    match m.ai.mind.activity() {
        None => ("", ""),
        Some(Activity::Fight) => ("entity.piglin.angry", "angry"),
        Some(_) if s.is_some_and(|s| s.base.converting) => RETREAT,
        Some(Activity::Avoid) if s.is_some_and(|s| s.near_avoid_target) => RETREAT,
        Some(Activity::AdmireItem) => ("entity.piglin.admiring_item", "admire"),
        Some(Activity::Celebrate) => ("entity.piglin.celebrate", "celebrate"),
        Some(_) if sees_player_holding_loved_item(m) => ("entity.piglin.jealous", ""),
        Some(_) if near_repellent(m) => RETREAT,
        Some(_) => ("entity.piglin.ambient", "ambient"),
    }
}

/// `updateActivity`: the first of admiring, fighting, fleeing, celebrating, riding and
/// idling that it has cause for, with a sound when that changes; a baby whose ride is over
/// gets off, and the dance ends with the party.
fn update_activity(m: &mut Mob, cx: &mut Cx) {
    let old = m.ai.mind.activity();
    m.ai.mind.set_activity_to_first_valid(&[Activity::AdmireItem, Activity::Fight, Activity::Avoid, Activity::Celebrate, Activity::Ride, Activity::Idle]);
    st(m).near_avoid_target = is_near_avoid_target(m, cx);
    if m.ai.mind.activity() != old {
        let (java, bedrock) = sound_for_activity(m);
        if !java.is_empty() {
            let (v, p) = (m.b.sound_volume(m), combat::voice_pitch(m));
            combat::mob_sound(m, cx, java, bedrock, v, p);
        }
    }
    let fighting = m.ai.mind.has(Mem::AttackTarget);
    m.set_aggressive(fighting);
    if !m.ai.mind.has(Mem::RideTarget) && is_baby_riding_baby(m, cx) {
        cx.push(Action::Dismount { id: m.id });
    }
    if !m.ai.mind.has(Mem::CelebrateLocation) {
        m.ai.mind.erase(Mem::Dancing);
    }
    let dancing = m.ai.mind.has(Mem::Dancing);
    m.data.set_bool(meta::PIGLIN_IS_DANCING, dancing);
}

/// `PiglinSpecificSensor`: the nearest repellent block within 8 blocks (4 up or down; a
/// soul campfire only when lit), and among what it sees: hoglins to ride, hunt and count,
/// the grown piglins, the first player without gold armour it may attack, the first player
/// holding gold, its nemesis (a wither skeleton or wither) and the nearest zombified one.
struct PiglinSensor;

impl sense::Sense for PiglinSensor {
    fn requires(&self) -> &'static [Mem] {
        &[
            Mem::NearestVisibleLivingEntities,
            Mem::NearestLivingEntities,
            Mem::NearestVisibleNemesis,
            Mem::NearestTargetablePlayerNotWearingGold,
            Mem::NearestPlayerHoldingWantedItem,
            Mem::NearestVisibleHuntableHoglin,
            Mem::NearestVisibleBabyHoglin,
            Mem::NearestVisibleAdultPiglins,
            Mem::NearbyAdultPiglins,
            Mem::VisibleAdultPiglinCount,
            Mem::VisibleAdultHoglinCount,
            Mem::NearestRepellent,
            Mem::NearestVisibleZombified,
        ]
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        let reg = registry();
        let repellent = manhattan_find(m.block_pos(), 8, 4, 8, 20, |p| {
            let state = cx.view.block(p[0], p[1], p[2]);
            REPELLENTS.has(reg.block_index(state)) && (reg.block_of(state).name != "soul_campfire" || reg.prop(state, "lit") == Some("true"))
        });
        m.ai.mind.set_opt(Mem::NearestRepellent, repellent.map(Val::Pos));
        let (mut nemesis, mut huntable, mut baby_hoglin, mut zombified, mut no_gold, mut holding_gold) = (None, None, None, None, None, None);
        let mut adult_hoglins = 0;
        let mut adult_piglins = Vec::new();
        for id in sense::find_all(m, cx, |_, _| true) {
            let Some(e) = cx.scene.get(id) else { continue };
            let baby = e.has(Ent::BABY);
            if e.ty == ty::HOGLIN {
                if baby && baby_hoglin.is_none() {
                    baby_hoglin = Some(id);
                } else if !baby {
                    adult_hoglins += 1;
                    if huntable.is_none() && !e.has(Ent::NOT_HUNTABLE) {
                        huntable = Some(id);
                    }
                }
            } else if e.ty == ty::PIGLIN_BRUTE {
                adult_piglins.push(id);
            } else if e.ty == ty::PIGLIN {
                if !baby {
                    adult_piglins.push(id);
                }
            } else if e.player {
                if no_gold.is_none() && !is_wearing_safe_armor(e) && tasks::can_attack(m, cx, e) {
                    no_gold = Some(id);
                }
                if holding_gold.is_none() && !e.has(Ent::SPECTATOR) && is_player_holding_loved_item(e) {
                    holding_gold = Some(id);
                }
            } else if nemesis.is_none() && (e.ty == ty::WITHER_SKELETON || e.ty == ty::WITHER) {
                nemesis = Some(id);
            } else if zombified.is_none() && is_zombified(e) {
                zombified = Some(id);
            }
        }
        let nearby = piglin_base::find_nearby_adult_piglins(m, cx);
        let mind = &mut m.ai.mind;
        mind.set_opt(Mem::NearestVisibleNemesis, nemesis.map(Val::Entity));
        mind.set_opt(Mem::NearestVisibleHuntableHoglin, huntable.map(Val::Entity));
        mind.set_opt(Mem::NearestVisibleBabyHoglin, baby_hoglin.map(Val::Entity));
        mind.set_opt(Mem::NearestVisibleZombified, zombified.map(Val::Entity));
        mind.set_opt(Mem::NearestTargetablePlayerNotWearingGold, no_gold.map(Val::Entity));
        mind.set_opt(Mem::NearestPlayerHoldingWantedItem, holding_gold.map(Val::Entity));
        mind.set(Mem::NearbyAdultPiglins, Val::Entities(nearby));
        mind.set(Mem::VisibleAdultPiglinCount, Val::Int(adult_piglins.len() as i32));
        mind.set(Mem::NearestVisibleAdultPiglins, Val::Entities(adult_piglins));
        mind.set(Mem::VisibleAdultHoglinCount, Val::Int(adult_hoglins));
    }
}

// ----- the behaviours only piglins have -----

/// `StopHoldingItemIfNoLongerAdmiring`: done admiring, what the off hand holds (unless it
/// is a shield) is bartered or kept.
fn stop_holding_item_if_no_longer_admiring() -> Box<dyn brain::Task> {
    brain::one_shot(&[(Mem::AdmiringItem, Absent)], |m, cx| {
        let off = &m.equipment[slot::OFFHAND];
        if off.is_empty() || off.info().blocks_attacks || off.component("blocks_attacks").is_some() {
            return false;
        }
        stop_holding_off_hand_item(m, cx, true);
        true
    })
}

/// `StartAdmiringItemIfSeen`: gold it sees lying about is worth six seconds.
fn start_admiring_item_if_seen() -> Box<dyn brain::Task> {
    brain::one_shot(
        &[(Mem::NearestVisibleWantedItem, Present), (Mem::AdmiringItem, Absent), (Mem::AdmiringDisabled, Absent), (Mem::DisableWalkToAdmireItem, Absent)],
        |m, cx| {
            let Some(item) = m.ai.mind.entity(Mem::NearestVisibleWantedItem).and_then(|id| cx.scene.item(id)) else { return false };
            if !is_loved(&item.stack) {
                return false;
            }
            admire_gold_item(m);
            true
        },
    )
}

/// `StopAdmiringIfItemTooFarAway`: empty-handed with no wanted item within `max_dist`, it
/// stops admiring.
fn stop_admiring_if_item_too_far_away(max_dist: f64) -> Box<dyn brain::Task> {
    brain::one_shot(&[(Mem::AdmiringItem, Present), (Mem::NearestVisibleWantedItem, Registered)], move |m, cx| {
        if !m.equipment[slot::OFFHAND].is_empty() {
            return false;
        }
        let item = m.ai.mind.entity(Mem::NearestVisibleWantedItem).and_then(|id| cx.scene.item(id));
        if item.is_some_and(|i| m.dist_sqr(i.pos) < max_dist * max_dist) {
            return false;
        }
        m.ai.mind.erase(Mem::AdmiringItem);
        true
    })
}

/// `StopAdmiringIfTiredOfTryingToReachItem`: after `max_time` ticks of not getting to the
/// item it gives up, and does not walk to gold for `disable_time` ticks.
fn stop_admiring_if_tired_of_trying_to_reach_item(max_time: i32, disable_time: i64) -> Box<dyn brain::Task> {
    brain::one_shot(
        &[
            (Mem::AdmiringItem, Present),
            (Mem::NearestVisibleWantedItem, Present),
            (Mem::TimeTryingToReachAdmireItem, Registered),
            (Mem::DisableWalkToAdmireItem, Registered),
        ],
        move |m, _cx| {
            if !m.equipment[slot::OFFHAND].is_empty() {
                return false;
            }
            let mind = &mut m.ai.mind;
            match mind.int(Mem::TimeTryingToReachAdmireItem) {
                None => mind.set(Mem::TimeTryingToReachAdmireItem, Val::Int(0)),
                Some(t) if t > max_time => {
                    mind.erase(Mem::AdmiringItem);
                    mind.erase(Mem::TimeTryingToReachAdmireItem);
                    mind.set_for(Mem::DisableWalkToAdmireItem, Val::Bool(true), disable_time);
                }
                Some(t) => mind.set(Mem::TimeTryingToReachAdmireItem, Val::Int(t + 1)),
            }
            true
        },
    )
}

/// `StartHuntingHoglin`: a grown piglin that sees a hoglin to hunt, is angry at nobody and
/// has not hunted of late (nor has any grown piglin it sees) is angry at the hoglin, tells
/// the piglins near it, and the ones it sees have had their hunt too.
fn start_hunting_hoglin() -> Box<dyn brain::Task> {
    brain::one_shot(
        &[(Mem::NearestVisibleHuntableHoglin, Present), (Mem::AngryAt, Absent), (Mem::HuntedRecently, Absent), (Mem::NearestVisibleAdultPiglins, Registered)],
        |m, cx| {
            if m.is_baby() {
                return false;
            }
            let piglins = m.ai.mind.entities(Mem::NearestVisibleAdultPiglins).to_vec();
            if piglins.iter().any(|&id| cx.scene.get(id).is_some_and(|e| e.has(Ent::HUNTED_RECENTLY))) {
                return false;
            }
            let Some(target) = m.ai.mind.entity(Mem::NearestVisibleHuntableHoglin).and_then(|id| cx.scene.get(id)) else { return false };
            piglin_base::set_anger_target(m, cx, target);
            dont_kill_any_more_hoglins_for_a_while(m);
            piglin_base::broadcast_anger_target(m, cx, target);
            for id in piglins {
                cx.push(Action::Tell { id, about: target.id, f: told_hunt_is_on });
            }
            true
        },
    )
}

/// `RememberIfHoglinWasKilled`: the hoglin it fought lies dead, so it has hunted.
fn remember_if_hoglin_was_killed() -> Box<dyn brain::Task> {
    brain::one_shot(&[(Mem::AttackTarget, Present), (Mem::HuntedRecently, Registered)], |m, cx| {
        if m.ai.mind.entity(Mem::AttackTarget).and_then(|id| cx.scene.get(id)).is_some_and(|t| t.ty == ty::HOGLIN && !t.alive()) {
            dont_kill_any_more_hoglins_for_a_while(m);
        }
        true
    })
}

/// `EraseMemoryIf` with a test that looks at the world.
fn erase_memory_if(test: fn(&Mob, &Cx) -> bool, mem: Mem) -> Box<dyn brain::Task> {
    brain::one_shot(&[(mem, Present)], move |m, cx| {
        if test(m, cx) {
            m.ai.mind.erase(mem);
            true
        } else {
            false
        }
    })
}

/// `avoidRepellent`.
fn avoid_repellent() -> Box<dyn brain::Task> {
    tasks::walk_away_from_pos(Mem::NearestRepellent, 1.0, 8, false)
}

/// `babySometimesRideBabyHoglin`: every 10 to 40 seconds a baby that sees a baby hoglin
/// wants to ride it for 10 to 30 seconds.
fn baby_sometimes_ride_baby_hoglin() -> Box<dyn brain::Task> {
    let mut ticker = tasks::Ticker::new((200, 800));
    tasks::copy_memory_with_expiry(move |m, _cx| m.is_baby() && ticker.tick_down_and_check(m), Mem::NearestVisibleBabyHoglin, Mem::RideTarget, (200, 600))
}

/// `createLookBehaviors`: look at a player, a piglin or anything within 8 blocks.
fn look_behaviors() -> Vec<(Box<dyn brain::Task>, i32)> {
    vec![(tasks::look_at_entity_if(is_player, 8.0), 1), (tasks::look_at_entity_if(is_piglin, 8.0), 1), (tasks::look_at_entity_if(|_| true, 8.0), 1)]
}

/// `createIdleLookBehaviors`: one of those, or nothing for a while.
fn idle_look() -> Box<dyn brain::Task> {
    let mut list = look_behaviors();
    list.push((brain::do_nothing(30, 60), 1));
    brain::run_one(list)
}

/// `createIdleMovementBehaviors`: a stroll, walking up to a piglin, walking to what it
/// looks at (unless that is a player holding gold), or nothing for a while.
fn idle_movement() -> Box<dyn brain::Task> {
    brain::run_one(vec![
        (tasks::random_stroll(0.6), 2),
        (tasks::interact_with(is_piglin, 8, Mem::InteractionTarget, 0.6, 2), 2),
        (brain::trigger_if(|m| !sees_player_holding_loved_item(m), tasks::walk_to_look_target_if(|_| true, |_| 0.6, 3)), 2),
        (brain::do_nothing(30, 60), 1),
    ])
}

/// `BRAIN_PROVIDER` and `PiglinAi.getActivities`.
fn make_brain(m: &mut Mob) {
    let mut b = Brain::new();
    b.memories(&[
        Mem::SpearFleeingTime,
        Mem::SpearFleeingPosition,
        Mem::SpearChargePosition,
        Mem::SpearEngageTime,
        Mem::AngryAt,
        Mem::UniversalAnger,
        Mem::AvoidTarget,
        Mem::AdmiringItem,
        Mem::TimeTryingToReachAdmireItem,
        Mem::AdmiringDisabled,
        Mem::DisableWalkToAdmireItem,
        Mem::CelebrateLocation,
        Mem::Dancing,
        Mem::HuntedRecently,
        Mem::RideTarget,
        Mem::AteRecently,
        Mem::CantReachWalkTargetSince,
        Mem::InteractionTarget,
        Mem::NearestVisibleAttackablePlayer,
        Mem::NearestVisiblePlayer,
    ]);
    b.sensor(sense::NearestLiving).sensor(sense::Players).sensor(sense::NearestItems).sensor(sense::HurtBy).sensor(PiglinSensor);
    b.activity(
        Activity::Core,
        0,
        vec![
            tasks::look_at_target_sink(45, 90),
            tasks::move_to_target_sink(),
            tasks::interact_with_door(),
            // `babyAvoidNemesis`, `avoidZombified`: for 5 to 7 seconds.
            tasks::copy_memory_with_expiry(|m, _cx| m.is_baby(), Mem::NearestVisibleNemesis, Mem::AvoidTarget, (100, 140)),
            tasks::copy_memory_with_expiry(|m, cx| is_near_zombified(m, cx), Mem::NearestVisibleZombified, Mem::AvoidTarget, (100, 140)),
            stop_holding_item_if_no_longer_admiring(),
            start_admiring_item_if_seen(),
            tasks::start_celebrating_if_target_dead(300, wants_to_dance),
            tasks::stop_being_angry_if_target_dead(),
        ],
    );
    b.activity(
        Activity::Idle,
        10,
        vec![
            tasks::look_at_entity_if(is_player_holding_loved_item, 14.0),
            tasks::start_attacking_if(is_adult, find_target),
            brain::trigger_if(piglin_base::can_hunt, start_hunting_hoglin()),
            avoid_repellent(),
            baby_sometimes_ride_baby_hoglin(),
            idle_look(),
            idle_movement(),
            tasks::set_look_and_interact(is_player, 4),
        ],
    );
    b.activity_needing(
        Activity::AdmireItem,
        10,
        vec![
            tasks::go_to_wanted_item(is_not_holding_loved_item_in_off_hand, 1.0, true, 9),
            stop_admiring_if_item_too_far_away(9.0),
            stop_admiring_if_tired_of_trying_to_reach_item(200, 200),
        ],
        Mem::AdmiringItem,
    );
    b.activity_needing(
        Activity::Fight,
        10,
        vec![
            tasks::stop_attacking_if_target_invalid_with(|m, cx, t| !is_nearest_valid_target(m, cx, t), |_, _, _| {}, true),
            brain::trigger_if(has_crossbow, tasks::back_up_if_too_close(5, 0.75)),
            tasks::walk_to_attack_target_if_out_of_reach(|_| 1.0),
            brain::spear::spear_approach(1.0, 10.0),
            brain::spear::spear_attack(1.0, 1.0, 2.0),
            brain::spear::spear_retreat(1.0),
            tasks::melee_attack(20),
            tasks::crossbow_attack(),
            remember_if_hoglin_was_killed(),
            erase_memory_if(is_near_zombified, Mem::AttackTarget),
        ],
        Mem::AttackTarget,
    );
    b.activity_needing(
        Activity::Celebrate,
        10,
        vec![
            avoid_repellent(),
            tasks::look_at_entity_if(is_player_holding_loved_item, 14.0),
            tasks::start_attacking_if(is_adult, find_target),
            brain::trigger_if(|m| !is_dancing(m), tasks::go_to_target_location(Mem::CelebrateLocation, 2, 1.0)),
            brain::trigger_if(is_dancing, tasks::go_to_target_location(Mem::CelebrateLocation, 4, 0.6)),
            brain::run_one(vec![(tasks::look_at_entity_if(is_piglin, 8.0), 1), (tasks::random_stroll_within(0.6, 2, 1), 1), (brain::do_nothing(10, 20), 1)]),
        ],
        Mem::CelebrateLocation,
    );
    b.activity_needing(
        Activity::Avoid,
        10,
        vec![
            tasks::walk_away_from_entity(Mem::AvoidTarget, 1.0, 12, true),
            idle_look(),
            idle_movement(),
            erase_memory_if(wants_to_stop_fleeing, Mem::AvoidTarget),
        ],
        Mem::AvoidTarget,
    );
    let mut riding_look = look_behaviors();
    riding_look.push((brain::one_shot(&[], |_, _| true), 1));
    b.activity_needing(
        Activity::Ride,
        10,
        vec![
            tasks::mount(0.8),
            tasks::look_at_entity_if(is_player_holding_loved_item, 8.0),
            brain::trigger_if(|m| m.vehicle.is_some(), brain::run_one(riding_look)),
            tasks::dismount_or_skip_mounting(8, wants_to_stop_riding),
        ],
        Mem::RideTarget,
    );
    b.install(m);
}

/// `getTopPassenger(vehicle, counter)`: up the stack of riders, at most `counter` high.
fn top_passenger(cx: &Cx, vehicle: i32, counter: i32) -> i32 {
    if counter == 1 {
        return vehicle;
    }
    let Some(v) = cx.scene.get(vehicle).filter(|v| v.has(Ent::RIDDEN)) else { return vehicle };
    match cx.scene.near(&v.bb.inflate(4.0, 4.0, 4.0)).filter(|e| e.vehicle == Some(vehicle)).min_by_key(|e| e.id) {
        Some(p) => top_passenger(cx, p.id, counter - 1),
        None => vehicle,
    }
}

impl Behavior for Piglin {
    fn create(&self, m: &mut Mob) {
        m.xp_reward = 5;
        st(m);
        piglin_base::create(m);
    }
    fn goals(&self, m: &mut Mob) {
        make_brain(m);
    }
    /// `finalizeSpawn`: one in five is a baby; a grown one holds a crossbow or a golden
    /// sword (now and then a golden spear) and may wear gold. It has "hunted of late" for
    /// 30 to 120 seconds (`initMemories`). Piglins of a structure come as the structure
    /// says.
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if m.spawn_reason != SpawnReason::Structure {
            if m.rng.float() < 0.2 {
                set_baby(m, true);
            } else if !m.is_baby() {
                let weapon = if (m.rng.float() as f64) < 0.5 {
                    "crossbow"
                } else if m.rng.int(10) == 0 {
                    "golden_spear"
                } else {
                    "golden_sword"
                };
                difficulty::equip(m, slot::MAINHAND, weapon);
            }
        }
        dont_kill_any_more_hoglins_for_a_while(m);
        if !m.is_baby() {
            for (s, item) in [(slot::HEAD, "golden_helmet"), (slot::CHEST, "golden_chestplate"), (slot::LEGS, "golden_leggings"), (slot::FEET, "golden_boots")]
            {
                if m.rng.float() < 0.1 {
                    difficulty::equip(m, s, item);
                }
            }
        }
        let local = difficulty::at(cx, m.block_pos());
        difficulty::populate_enchantments(m, &local);
        finalize_base(m, cx, group);
    }
    // A baby has its own size (`BABY_DIMENSIONS`) instead of half the adult's.
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        if m.is_baby() { (0.49, 0.98, 0.78) } else { (m.t.width, m.t.height, m.t.eye) }
    }
    fn seat(&self, m: &Mob, index: usize) -> [f64; 3] {
        if m.is_baby() { ride::rotate([0.0, 0.98 * m.scale(), 0.0], m.yaw) } else { ride::default_seat(m, index) }
    }
    fn vehicle_point(&self, m: &Mob, _vehicle_width: f64) -> [f64; 3] {
        if m.is_baby() { ride::rotate([0.0, 0.1875 * m.scale(), 0.0], m.yaw) } else { ride::default_vehicle_point(m) }
    }
    /// `startRiding`: a baby getting on a hoglin sits on top of whoever rides it already,
    /// at most three high.
    fn vehicle_to_ride(&self, m: &Mob, cx: &Cx, vehicle: i32) -> i32 {
        if m.is_baby() && cx.scene.get(vehicle).is_some_and(|v| v.ty == ty::HOGLIN) { top_passenger(cx, vehicle, 3) } else { vehicle }
    }
    /// `customServerAiStep`: the brain, then the time outside the Nether. Before it turns
    /// into a zombified piglin it drops what it admired and what it carried.
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        piglin_base::before_brain(m, cx);
        brain::tick(m, cx);
        update_activity(m, cx);
        brain::sync_target(m, cx);
        if piglin_base::conversion_due(m) {
            cancel_admiring(m, cx);
            for stack in take_inventory(m) {
                combat::drop_item(m, cx, stack);
            }
            piglin_base::finish_conversion(m, cx, ("entity.piglin.converted_to_zombified", "converted_to_zombified"));
        }
    }
    /// `hurtServer`: what `PiglinAi.wasHurtBy` makes of a living attacker.
    fn after_hurt(&self, m: &mut Mob, cx: &mut Cx, d: &Damage, _amount: f32) {
        if let Some(a) = d.attacker.and_then(|id| cx.scene.get(id)).filter(|e| e.living()) {
            was_hurt_by(m, cx, a);
        }
    }
    /// `mobInteract`: a grown piglin takes a gold ingot it is offered and looks at it.
    fn interact(&self, m: &mut Mob, cx: &mut Cx, _player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if !can_admire(m, item) {
            return Interact::Pass;
        }
        hold_in_off_hand(m, cx, item.with_count(1));
        admire_gold_item(m);
        stop_walking(m);
        let mut left = item.clone();
        left.shrink(1);
        Interact::Consume(left)
    }
    /// `dropCustomDeathLoot`: everything it carried.
    fn drop_custom_loot(&self, m: &mut Mob, cx: &mut Cx, _d: &Damage, _by_player: bool, _looting: u8) {
        for stack in take_inventory(m) {
            combat::drop_item(m, cx, stack);
        }
    }
    fn wants_to_pick_up(&self, m: &Mob, cx: &Cx, item: &ItemStack) -> bool {
        cx.mob_griefing && m.can_pick_up_loot && wants_to_pickup(m, item)
    }
    fn pick_up_item(&self, m: &mut Mob, cx: &mut Cx, stack: &mut ItemStack) {
        pick_up(m, cx, stack);
    }
    /// Gold and its favourite weapons beat anything else; Curse of Binding stays on.
    fn can_replace_current_item(&self, m: &Mob, new: &ItemStack, current: &ItemStack, s: usize) -> bool {
        if pickup::prevents_armor_change(current) {
            return false;
        }
        let preferred = self.preferred_weapon_type(m);
        let wanted = |i: &ItemStack| is_loved(i) || (!i.is_empty() && preferred.is_some_and(|t| t.has(i.id)));
        match (wanted(new), wanted(current)) {
            (true, false) => true,
            (false, true) => false,
            _ => pickup::can_replace_current_item(m, new, current, s),
        }
    }
    /// `getPreferredWeaponType`: crossbows (and golden spears) for the grown.
    fn preferred_weapon_type(&self, m: &Mob) -> Option<&'static ItemTag> {
        if m.is_baby() { None } else { Some(&PREFERRED_WEAPONS) }
    }
    fn can_use_non_melee_weapon(&self, _m: &Mob, item: &ItemStack) -> bool {
        crossbow::is_crossbow(item) || goals::spear::kinetic(item).is_some()
    }
    fn set_charging_crossbow(&self, m: &mut Mob, on: bool) {
        m.data.set_bool(meta::PIGLIN_IS_CHARGING_CROSSBOW, on);
    }
    /// `performRangedAttack`: the crossbow shoots at speed 1.6.
    fn perform_ranged_attack(&self, m: &mut Mob, cx: &mut Cx, target: i32, _power: f32) {
        if let Some(t) = cx.scene.get(target) {
            crossbow::perform_attack(m, cx, t, 1.6);
        }
    }
    /// `Piglin.getBaseExperienceReward`: nothing more for what it wears.
    fn xp_reward(&self, m: &mut Mob, _cx: &mut Cx) -> i32 {
        m.xp_reward
    }
    /// `AbstractPiglin.playAmbientSound`: silent unless idle.
    fn play_ambient(&self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !m.ai.mind.is_active(Activity::Idle)
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        sound_for_activity(m)
    }
    /// What Bedrock needs to pose it: a crossbow in the main hand, whether it is loaded, and
    /// gold in the off hand.
    fn equipment_changed(&self, m: &mut Mob, _cx: &mut Cx) {
        let main = &m.equipment[slot::MAINHAND];
        let (holds, loaded) = (crossbow::is_crossbow(main), !crossbow::charged(main).is_empty());
        let admiring = is_loved(&m.equipment[slot::OFFHAND]);
        m.data.set_ranged(holds);
        m.data.set_charged(holds && loaded);
        m.data.set_admiring(admiring);
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        piglin_base::save(m, c);
        c.insert("IsBaby", Tag::Byte(m.is_baby() as i8));
        c.insert("CannotHunt", Tag::Byte(state(m).is_some_and(|s| s.cannot_hunt) as i8));
        c.insert("Inventory", Tag::List(10, inventory(m).iter().map(|s| Tag::Compound(s.to_nbt())).collect()));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        piglin_base::load(m, c);
        set_baby(m, c.int("IsBaby").unwrap_or(0) != 0);
        st(m).cannot_hunt = c.int("CannotHunt").unwrap_or(0) != 0;
        // `fromItemList`: the stacks are added again one by one.
        st(m).inventory = Default::default();
        for t in c.list("Inventory").unwrap_or(&[]) {
            if let Tag::Compound(i) = t {
                let _ = add_to_inventory(m, ItemStack::from_nbt(i));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::java_first_float;

    #[test]
    fn the_dance_roll_is_javas() {
        // `new Random(seed).nextFloat()`: the top 24 bits of what `nextDouble()` gives
        // (0.730967787376657, 0.7275636800328681, 0.7308781907032909).
        assert_eq!(java_first_float(0), 0.73096776);
        assert_eq!(java_first_float(42), 0.7275637);
        assert_eq!(java_first_float(1), 0.7308782);
        // Neighbouring game ticks roll nearly the same number, so dances come in spells of
        // about a minute; over a long time one tick in ten makes a dance.
        let dances = (0..1_000_000u64).filter(|&t| java_first_float(t) < 0.1).count();
        assert!((90_000..110_000).contains(&dances), "{dances}");
    }
}
