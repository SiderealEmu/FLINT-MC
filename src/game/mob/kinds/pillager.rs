//! Pillagers (vanilla `Pillager`): illagers with crossbows. They load, wait a second or
//! two and shoot at players, villagers and iron golems within eight blocks, keep their
//! distance otherwise, and walk in patrols. One in 300 spawns with a Piercing crossbow.
//! A pillager carries five slots of loot (white banners, in a raid).

use crate::game::mob::scene::Kinds;
use super::super::crossbow;
use super::super::difficulty;
use super::super::goals::basic::{Float, LookAtPlayer, LookTarget, RandomStroll};
use super::super::goals::combat::AvoidEntity;
use super::super::goals::monster::RangedCrossbowAttack;
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget};
use super::super::scene::Ent;
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::{TYPES, base, id as ty, meta};
use super::super::{Cx, Mob, slot};
use super::animal::ItemTag;
use super::raider::{self, HoldGroundAttack};
use super::{Behavior, Kind};
use crate::data::items::item_id;
use crate::game::ItemStack;
use crate::game::enchant;
use crate::nbt::{Compound, Tag};

pub struct Pillager;

pub static PILLAGER: Pillager = Pillager;

static PREFERRED_WEAPONS: ItemTag = ItemTag::new("pillager_preferred_weapons");

/// `INVENTORY_SIZE`.
pub const INVENTORY: usize = 5;

/// The loot a pillager carries (`SimpleContainer(5)`).
pub fn inventory(m: &Mob) -> &[ItemStack] {
    match &m.kind {
        Kind::Pillager { inventory } => inventory,
        _ => &[],
    }
}

pub fn inventory_mut(m: &mut Mob) -> &mut Vec<ItemStack> {
    if !matches!(m.kind, Kind::Pillager { .. }) {
        m.kind = Kind::Pillager { inventory: Vec::new() };
    }
    match &mut m.kind {
        Kind::Pillager { inventory } => inventory,
        _ => unreachable!(),
    }
}

/// `SimpleContainer.addItem`: onto matching stacks, then into empty slots; what does not
/// fit is returned.
fn add_to_inventory(m: &mut Mob, mut stack: ItemStack) -> ItemStack {
    if stack.is_empty() {
        return ItemStack::EMPTY;
    }
    let inv = inventory_mut(m);
    inv.resize(INVENTORY, ItemStack::EMPTY);
    for s in inv.iter_mut() {
        if !s.is_empty() && s.stacks_with(&stack) {
            let moved = stack.count.min(s.max_stack().saturating_sub(s.count));
            s.count += moved;
            stack.shrink(moved);
            if stack.is_empty() {
                return ItemStack::EMPTY;
            }
        }
    }
    for s in inv.iter_mut() {
        if s.is_empty() {
            *s = std::mem::take(&mut stack);
            return ItemStack::EMPTY;
        }
    }
    stack
}

/// `villager` and `wandering_trader`: what pillagers shoot at besides players and golems.
fn villager(_: &Mob, _: &Cx, e: &Ent) -> bool {
    TYPES[e.ty as usize].is_a(base::ABSTRACTVILLAGER)
}

fn iron_golem(_: &Mob, _: &Cx, e: &Ent) -> bool {
    e.ty == ty::IRON_GOLEM
}

fn creaking(_: &Mob, _: &Cx, e: &Ent) -> bool {
    e.ty == ty::CREAKING
}

/// `HurtByTargetGoal(this, Raider.class)`: hits from other raiders are let go.
pub fn raider_type(t: u16) -> bool {
    TYPES[t as usize].is_a(base::RAIDER)
}

impl Behavior for Pillager {
    fn create(&self, m: &mut Mob) {
        inventory_mut(m);
    }
    fn goals(&self, m: &mut Mob) {
        raider::patrol_goals(m);
        let float = Float::new(m);
        m.ai.goals.add(0, float);
        m.ai.goals.add(1, AvoidEntity::new(creaking, 8.0, 1.0, 1.2).only(Kinds::One(ty::CREAKING)));
        m.ai.goals.add(2, HoldGroundAttack::new(10.0));
        m.ai.goals.add(3, RangedCrossbowAttack::new(1.0, 8.0));
        m.ai.goals.add(8, RandomStroll::new(0.6));
        m.ai.goals.add(9, LookAtPlayer::new(LookTarget::Player, 15.0).probability(1.0));
        m.ai.goals.add(10, LookAtPlayer::new(LookTarget::Base(base::MOB), 15.0));
        m.ai.targets.add(1, HurtByTarget::new().ignoring(raider_type).alert_others());
        m.ai.targets.add(2, NearestAttackableTarget::players(true));
        m.ai.targets.add(3, NearestAttackableTarget::of(villager, false).only(Kinds::Is(base::ABSTRACTVILLAGER)));
        m.ai.targets.add(3, NearestAttackableTarget::of(iron_golem, true).only(Kinds::One(ty::IRON_GOLEM)));
    }
    /// `finalizeSpawn`: a crossbow (enchanted as any mob's weapon may be, and one in 300
    /// with Piercing), then the raider's part.
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        m.set_item(slot::MAINHAND, ItemStack::new(item_id("crossbow").unwrap_or(0), 1));
        let local = difficulty::at(cx, m.block_pos());
        difficulty::populate_enchantments(m, &local);
        // `enchantSpawnedWeapon`: `PILLAGER_SPAWN_CROSSBOW` (Piercing I).
        if m.rng.int(300) == 0 && crossbow::is_crossbow(&m.equipment[slot::MAINHAND]) {
            if let Some(e) = enchant::by_key("piercing") {
                let item = &mut m.equipment[slot::MAINHAND];
                let comp = enchant::component_of(item);
                let mut list = enchant::read(item, comp);
                enchant::upgrade(&mut list, e.id, 1);
                enchant::write(item, comp, &list);
                m.equipment_dirty = true;
            }
        }
        raider::finalize(m, m.spawn_reason);
        finalize_base(m, cx, group);
    }
    /// `getMaxSpawnClusterSize`: one at a time.
    fn spawn_group_full(&self, _m: &Mob, size: i32) -> bool {
        size >= 1
    }
    fn can_attack(&self, _m: &Mob, t: &Ent) -> bool {
        raider::illager_can_attack(t)
    }
    /// `getWalkTargetValue`: one spot is as good as another.
    fn walk_target_value(&self, _m: &Mob, _cx: &Cx, _p: [i32; 3]) -> f32 {
        0.0
    }
    /// `Raider.updateNoActionTime`: raiders grow idle twice as fast, in any light.
    fn update_no_action_time(&self, m: &mut Mob, _cx: &Cx) {
        m.no_action_time += 2;
    }
    fn remove_when_far_away(&self, m: &Mob, dist_sqr: f64) -> bool {
        raider::remove_when_far_away(m, dist_sqr)
    }
    fn requires_persistence(&self, m: &Mob) -> bool {
        raider::requires_persistence(m)
    }
    fn preferred_weapon_type(&self, _m: &Mob) -> Option<&'static ItemTag> {
        Some(&PREFERRED_WEAPONS)
    }
    fn can_use_non_melee_weapon(&self, _m: &Mob, item: &ItemStack) -> bool {
        crossbow::is_crossbow(item)
    }
    fn set_charging_crossbow(&self, m: &mut Mob, on: bool) {
        m.data.set_bool(meta::PILLAGER_IS_CHARGING_CROSSBOW, on);
    }
    /// `performRangedAttack`: the crossbow shoots at speed 1.6.
    fn perform_ranged_attack(&self, m: &mut Mob, cx: &mut Cx, target: i32, _power: f32) {
        if let Some(t) = cx.scene.get(target) {
            crossbow::perform_attack(m, cx, t, 1.6);
        }
    }
    /// `Raider.aiStep`: joining a raid nearby.
    fn pre_ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        raider::pre_ai_step(m, cx);
    }
    /// What Bedrock needs to pose it: a crossbow in the main hand, and whether it is loaded.
    fn ai_step(&self, m: &mut Mob, _cx: &mut Cx) {
        raider::sync_bedrock(m);
    }
    fn equipment_changed(&self, m: &mut Mob, _cx: &mut Cx) {
        let main = &m.equipment[slot::MAINHAND];
        let (holds, loaded) = (crossbow::is_crossbow(main), !crossbow::charged(main).is_empty());
        m.data.set_ranged(holds);
        m.data.set_charged(holds && loaded);
    }
    /// `pickUpItem`: banners only (worn), and white banners into the bag while raiding.
    fn pick_up_item(&self, m: &mut Mob, cx: &mut Cx, stack: &mut ItemStack) {
        if stack.info().name.ends_with("_banner") {
            super::super::pickup::pick_up_item(m, cx, stack);
        } else if raider::in_raid(m) && stack.info().name == "white_banner" {
            let left = add_to_inventory(m, stack.clone());
            *stack = left;
        }
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        let items: Vec<Tag> = inventory(m).iter().filter(|s| !s.is_empty()).map(|s| Tag::Compound(s.to_nbt())).collect();
        c.insert("Inventory", Tag::List(10, items));
    }
    /// `readAdditionalSaveData`: the bag, and a loaded pillager always picks loot up.
    fn load(&self, m: &mut Mob, c: &Compound) {
        inventory_mut(m).clear();
        for t in c.list("Inventory").unwrap_or(&[]) {
            if let Tag::Compound(i) = t {
                let _ = add_to_inventory(m, ItemStack::from_nbt(i));
            }
        }
        m.can_pick_up_loot = true;
    }
}
