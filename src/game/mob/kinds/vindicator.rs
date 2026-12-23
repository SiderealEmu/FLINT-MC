//! Vindicators (vanilla `Vindicator`): axe-wielding illagers that run at players,
//! villagers and iron golems. One named "Johnny" goes for any living thing. Where a raid
//! goes on they plan paths through doors, and those in it open them or, on Normal and
//! Hard, break them down.

use crate::game::mob::scene::Kinds;
use super::super::difficulty;
use super::super::goal::{Goal, flag, reduced};
use super::super::goals::basic::{Float, LookAtPlayer, LookTarget, RandomStroll};
use super::super::goals::combat::{AvoidEntity, MeleeAttack};
use super::super::goals::door::{BreakDoor, OpenDoor};
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget};
use super::super::scene::Ent;
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::{TYPES, base, id as ty};
use super::super::{Cx, Difficulty, Mob, slot};
use super::pillager::raider_type;
use super::raider::{self, HoldGroundAttack};
use super::{Behavior, Kind};
use crate::data::items::item_id;
use crate::game::ItemStack;
use crate::goal_any;
use crate::nbt::{Compound, Tag};

pub struct Vindicator;

pub static VINDICATOR: Vindicator = Vindicator;

/// `isJohnny`.
pub fn is_johnny(m: &Mob) -> bool {
    matches!(m.kind, Kind::Vindicator { johnny: true })
}

fn set_johnny(m: &mut Mob, on: bool) {
    m.kind = Kind::Vindicator { johnny: on };
}

fn villager(_: &Mob, _: &Cx, e: &Ent) -> bool {
    TYPES[e.ty as usize].is_a(base::ABSTRACTVILLAGER)
}

fn iron_golem(_: &Mob, _: &Cx, e: &Ent) -> bool {
    e.ty == ty::IRON_GOLEM
}

fn creaking(_: &Mob, _: &Cx, e: &Ent) -> bool {
    e.ty == ty::CREAKING
}

/// `LivingEntity.attackable`: any living thing but an armor stand.
fn attackable(_: &Mob, _: &Cx, e: &Ent) -> bool {
    e.living() && e.ty != ty::ARMOR_STAND
}

/// `VindicatorJohnnyAttackGoal`: Johnny attacks the nearest living thing it can see and
/// reach, players included, checking every tick.
#[derive(Clone)]
struct JohnnyAttack(NearestAttackableTarget);

impl Goal for JohnnyAttack {
    fn flags(&self) -> u8 {
        self.0.flags()
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        is_johnny(m) && self.0.can_use(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.start(m, cx);
        m.no_action_time = 0;
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
    }
    goal_any!();
}

/// `Vindicator.VindicatorBreakDoorGoal`: in a raid going on, now and then.
#[derive(Clone)]
struct RaidBreakDoor(BreakDoor);

impl Goal for RaidBreakDoor {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        raider::has_active_raid(m, cx) && m.rng.int(reduced(10)) == 0 && self.0.can_use(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        raider::has_active_raid(m, cx) && self.0.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.start(m, cx);
        m.no_action_time = 0;
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.tick(m, cx);
    }
    goal_any!();
}

/// `AbstractIllager.RaiderOpenDoorGoal` (only vindicators have it).
#[derive(Clone)]
struct RaidOpenDoor(OpenDoor);

impl Goal for RaidOpenDoor {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_use(m, cx) && raider::has_active_raid(m, cx)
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
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.tick(m, cx);
    }
    goal_any!();
}

impl Behavior for Vindicator {
    fn create(&self, m: &mut Mob) {
        set_johnny(m, false);
    }
    fn goals(&self, m: &mut Mob) {
        raider::patrol_goals(m);
        let float = Float::new(m);
        m.ai.goals.add(0, float);
        m.ai.goals.add(1, AvoidEntity::new(creaking, 8.0, 1.0, 1.2).only(Kinds::One(ty::CREAKING)));
        m.ai.goals.add(2, RaidBreakDoor(BreakDoor::new(|d| matches!(d, Difficulty::Normal | Difficulty::Hard))));
        m.ai.goals.add(3, RaidOpenDoor(OpenDoor::new(false)));
        m.ai.goals.add(4, HoldGroundAttack::new(10.0));
        m.ai.goals.add(5, MeleeAttack::new(1.0, false));
        m.ai.targets.add(1, HurtByTarget::new().ignoring(raider_type).alert_others());
        m.ai.targets.add(2, NearestAttackableTarget::players(true));
        m.ai.targets.add(3, NearestAttackableTarget::of(villager, true).only(Kinds::Is(base::ABSTRACTVILLAGER)));
        m.ai.targets.add(3, NearestAttackableTarget::of(iron_golem, true).only(Kinds::One(ty::IRON_GOLEM)));
        m.ai.targets.add(4, JohnnyAttack(NearestAttackableTarget::living(attackable, true).interval(0).must_reach()));
        m.ai.goals.add(8, RandomStroll::new(0.6));
        m.ai.goals.add(9, LookAtPlayer::new(LookTarget::Player, 3.0).probability(1.0));
        m.ai.goals.add(10, LookAtPlayer::new(LookTarget::Base(base::MOB), 8.0));
    }
    /// `finalizeSpawn`: the raider's part first, then an iron axe (out of raids), which may
    /// be enchanted.
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        raider::finalize(m, m.spawn_reason);
        finalize_base(m, cx, group);
        if !raider::in_raid(m) {
            m.set_item(slot::MAINHAND, ItemStack::new(item_id("iron_axe").unwrap_or(0), 1));
        }
        let local = difficulty::at(cx, m.block_pos());
        difficulty::populate_enchantments(m, &local);
    }
    /// `Raider.aiStep`: joining a raid nearby.
    fn pre_ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        raider::pre_ai_step(m, cx);
    }
    fn ai_step(&self, m: &mut Mob, _cx: &mut Cx) {
        raider::sync_bedrock(m);
    }
    /// `customServerAiStep`: it plans paths through doors only where a raid is going on
    /// (`isRaided`).
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        if !m.no_ai {
            m.ai.nav.can_open_doors = cx.scene.raid_at(m.block_pos()).is_some();
        }
    }
    fn can_attack(&self, _m: &Mob, t: &Ent) -> bool {
        raider::illager_can_attack(t)
    }
    fn update_no_action_time(&self, m: &mut Mob, _cx: &Cx) {
        m.no_action_time += 2;
    }
    fn remove_when_far_away(&self, m: &Mob, dist_sqr: f64) -> bool {
        raider::remove_when_far_away(m, dist_sqr)
    }
    fn requires_persistence(&self, m: &Mob) -> bool {
        raider::requires_persistence(m)
    }
    /// `setCustomName`: a vindicator named "Johnny" is Johnny for good.
    fn custom_name_set(&self, m: &mut Mob) {
        if !is_johnny(m) && m.custom_name.as_ref().is_some_and(|n| crate::text::Text((**n).clone()).to_plain() == "Johnny") {
            set_johnny(m, true);
        }
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        if is_johnny(m) {
            c.insert("Johnny", Tag::Byte(1));
        }
    }
    /// The saved flag wins over the name (vanilla reads it after the name): a vindicator
    /// summoned with the name "Johnny" in its data is not Johnny; one named later is.
    fn load(&self, m: &mut Mob, c: &Compound) {
        set_johnny(m, c.int("Johnny").is_some_and(|v| v != 0));
    }
}
