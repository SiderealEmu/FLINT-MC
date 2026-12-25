//! Illusioners (vanilla `Illusioner`): bow-wielding spellcasters. They turn invisible for a
//! minute (Java clients then draw mirror images around them), blind each new target on Hard
//! days, and shoot arrows like a skeleton. Bedrock has no illusioner: it is shown as an
//! evoker, and its images as bodies of their own (`bedrock/conn/mirrors.rs`).

use crate::game::mob::scene::Kinds;
use super::super::goals::basic::{Float, LookAtPlayer, LookTarget, RandomStroll};
use super::super::goals::combat::AvoidEntity;
use super::super::goals::monster::{RangedBowAttack, bow_hand};
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget};
use super::super::projectile as pj;
use super::super::scene::Ent;
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::{TYPES, base, id as ty, meta};
use super::super::{Action, Cx, Mob, Spawned, combat, slot};
use super::pillager::raider_type;
use super::raider;
use super::spellcaster::{self, CastingSpell, Spell, UseSpell};
use super::Behavior;
use crate::data::items::item_id;
use crate::game::ItemStack;
use crate::game::effect::{self, Effect};
use crate::nbt::Compound;

pub struct Illusioner;

pub static ILLUSIONER: Illusioner = Illusioner;

fn creaking(_: &Mob, _: &Cx, e: &Ent) -> bool {
    e.ty == ty::CREAKING
}

fn villager(_: &Mob, _: &Cx, e: &Ent) -> bool {
    TYPES[e.ty as usize].is_a(base::ABSTRACTVILLAGER)
}

fn iron_golem(_: &Mob, _: &Cx, e: &Ent) -> bool {
    e.ty == ty::IRON_GOLEM
}

/// `IllusionerMirrorSpellGoal.performSpellCasting`: a minute of invisibility.
pub fn disappear(m: &mut Mob) {
    combat::add_effect(m, Effect::new(effect::INVISIBILITY, 1200, 0));
}

/// `IllusionerBlindnessSpellGoal.performSpellCasting`: the target is blinded for 20 seconds.
pub fn blind(m: &mut Mob, cx: &mut Cx) {
    if let Some(target) = m.target {
        cx.push(Action::AddEffect { target, effect: Effect::new(effect::BLINDNESS, 400, 0), source: Some(m.id) });
    }
}

/// `#arrows`: what a bow fires from a hand.
fn is_arrow(s: &ItemStack) -> bool {
    !s.is_empty() && crate::data::items::tags().item("arrows").is_some_and(|t| t.contains(s.id))
}

impl Behavior for Illusioner {
    fn create(&self, m: &mut Mob) {
        spellcaster::create(m);
        m.xp_reward = 5;
    }
    fn goals(&self, m: &mut Mob) {
        raider::patrol_goals(m);
        let float = Float::new(m);
        m.ai.goals.add(0, float);
        m.ai.goals.add(1, CastingSpell);
        m.ai.goals.add(3, AvoidEntity::new(creaking, 8.0, 1.0, 1.2).only(Kinds::One(ty::CREAKING)));
        m.ai.goals.add(4, UseSpell::new(Spell::Disappear));
        m.ai.goals.add(5, UseSpell::new(Spell::Blindness));
        m.ai.goals.add(6, RangedBowAttack::new(0.5, 20, 15.0));
        m.ai.goals.add(8, RandomStroll::new(0.6));
        m.ai.goals.add(9, LookAtPlayer::new(LookTarget::Player, 3.0).probability(1.0));
        m.ai.goals.add(10, LookAtPlayer::new(LookTarget::Base(base::MOB), 8.0));
        m.ai.targets.add(1, HurtByTarget::new().ignoring(raider_type).alert_others());
        let mut players = NearestAttackableTarget::players(true);
        players.base.unseen_memory = 300;
        m.ai.targets.add(2, players);
        let mut villagers = NearestAttackableTarget::of(villager, false).only(Kinds::Is(base::ABSTRACTVILLAGER));
        villagers.base.unseen_memory = 300;
        m.ai.targets.add(3, villagers);
        let mut golems = NearestAttackableTarget::of(iron_golem, false).only(Kinds::One(ty::IRON_GOLEM));
        golems.base.unseen_memory = 300;
        m.ai.targets.add(3, golems);
    }
    /// `finalizeSpawn`: a bow (never enchanted), then the raider's part.
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        m.set_item(slot::MAINHAND, ItemStack::new(item_id("bow").unwrap_or(0), 1));
        raider::finalize(m, m.spawn_reason);
        finalize_base(m, cx, group);
    }
    /// `Raider.aiStep`: joining a raid nearby.
    fn pre_ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        raider::pre_ai_step(m, cx);
    }
    fn ai_step(&self, m: &mut Mob, _cx: &mut Cx) {
        raider::sync_bedrock(m);
    }
    fn custom_ai(&self, m: &mut Mob, _cx: &mut Cx) {
        spellcaster::tick_down(m);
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
    /// `performRangedAttack`: an arrow at a third of the target's height, as a skeleton's.
    fn perform_ranged_attack(&self, m: &mut Mob, cx: &mut Cx, target: i32, power: f32) {
        let Some(t) = cx.scene.get(target).cloned() else { return };
        let bow = m.equipment[bow_hand(m)].clone();
        let ammo = [slot::OFFHAND, slot::MAINHAND].into_iter().map(|s| &m.equipment[s]).find(|s| is_arrow(s)).cloned();
        let ammo = ammo.unwrap_or_else(|| pj::default_item(ty::ARROW));
        let mut arrow = pj::mob_arrow(&pj::Shooter::of_mob(m), &ammo, power, Some(&bow), cx.difficulty);
        if bow.enchantment("flame") > 0 {
            arrow.fire_ticks = arrow.fire_ticks.max(2000);
            arrow.data.set_flag(meta::ENTITY_SHARED_FLAGS, super::super::data::flag::ON_FIRE, true);
        }
        let (xd, zd) = (t.pos[0] - m.pos[0], t.pos[2] - m.pos[2]);
        let yd = t.pos[1] + (t.bb.max[1] - t.bb.min[1]) / 3.0 - arrow.pos[1];
        let dist = (xd * xd + zd * zd).sqrt();
        let uncertainty = (14 - cx.difficulty as i32 * 4) as f32;
        pj::shoot(&mut arrow, [xd, yd + dist * 0.2, zd], 1.6, uncertainty);
        cx.push(Action::Spawn(Spawned(Box::new(arrow))));
        let pitch = 1.0 / (m.rng.float() * 0.4 + 0.8);
        combat::mob_sound(m, cx, "entity.skeleton.shoot", "bow", 1.0, pitch);
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        spellcaster::save(m, c);
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        spellcaster::load(m, c);
    }
}
