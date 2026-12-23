//! Witches (vanilla `Witch`).
//!
//! A witch throws splash potions at its target once every three seconds: slowness from
//! afar, poison at a healthy target, weakness up close now and then, harming otherwise.
//! It drinks potions for itself (water breathing under water, fire resistance when burning,
//! healing when hurt, swiftness when the target is far), walking slower while it drinks,
//! and shrugs off most magic damage. In a raid it heals the other raiders (a splash of
//! healing or regeneration) and, for ten seconds after it picks one to heal, leaves players
//! alone.

use crate::game::mob::scene::Kinds;
use super::super::goals::basic::{Float, LookAtPlayer, LookTarget, RandomLookAround, RandomStroll};
use super::super::goals::monster::RangedAttack;
use super::super::goal::{Goal, reduced};
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget};
use super::super::scene::Ent;
use super::super::types_gen::{TYPES, attr, base, id as ty, meta};
use super::super::{Action, Cx, Damage, Mob, Spawned, combat, projectile as pj, slot};
use super::{Behavior, Kind, own_sound};
use crate::data::items::item_id;
use crate::game::ItemStack;
use crate::game::effect::{self, potion_effects};
use crate::goal_any;
use crate::nbt::Tag;

pub struct Witch;

pub static WITCH: Witch = Witch;

/// `SPEED_MODIFIER_DRINKING`: -0.25 movement speed while it drinks.
const DRINKING: &str = "minecraft:drinking";
/// A potion takes 32 ticks to drink (`getUseDuration`).
const DRINK_TIME: i32 = 32;

fn state(m: &mut Mob) -> (&mut i32, &mut i32) {
    if !matches!(m.kind, Kind::Witch { .. }) {
        m.kind = Kind::Witch { using_time: 0, heal_cooldown: 0 };
    }
    match &mut m.kind {
        Kind::Witch { using_time, heal_cooldown } => (using_time, heal_cooldown),
        _ => unreachable!(),
    }
}

/// `usingTime`: ticks left of the potion being drunk.
fn using_time(m: &mut Mob) -> &mut i32 {
    state(m).0
}

/// The healing goal's cooldown.
fn heal_cooldown(m: &mut Mob) -> &mut i32 {
    state(m).1
}

/// `NearestHealableRaiderTargetGoal`: in a raid, half the times it looks (and not within
/// ten seconds of the last), the nearest raider it can see that is not a witch becomes its
/// target, to be healed.
#[derive(Clone)]
struct HealRaiders(NearestAttackableTarget);

impl Goal for HealRaiders {
    fn flags(&self) -> u8 {
        self.0.flags()
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if *heal_cooldown(m) > 0 || !m.rng.bool() || !super::raider::has_active_raid(m, cx) {
            return false;
        }
        self.0.can_use(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        *heal_cooldown(m) = reduced(200);
        self.0.start(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
    }
    goal_any!();
}

/// `NearestAttackableWitchTargetGoal`: players, but only while the healing goal is not
/// cooling down (`setCanAttack` in `aiStep`).
#[derive(Clone)]
struct AttackPlayers(NearestAttackableTarget);

impl Goal for AttackPlayers {
    fn flags(&self) -> u8 {
        self.0.flags()
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        *heal_cooldown(m) <= 0 && self.0.can_use(m, cx)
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
    goal_any!();
}

/// `isDrinkingPotion`.
pub fn is_drinking(m: &Mob) -> bool {
    m.data.bool(meta::WITCH_USING_ITEM)
}

/// `PotionContents.createItemStack`.
fn potion_item(item: &str, potion: &str) -> ItemStack {
    let mut s = ItemStack::new(item_id(item).unwrap_or(0), 1);
    s.set_component("potion_contents", Tag::String(format!("minecraft:{potion}")));
    s
}

/// The potion a witch that is not drinking reaches for, if any (the random rolls happen in
/// vanilla's order, whether or not the rest of each test holds).
fn pick_potion(m: &mut Mob, cx: &Cx) -> Option<&'static str> {
    if m.rng.float() < 0.15 && m.under_water() && !m.has_effect(effect::WATER_BREATHING) {
        return Some("water_breathing");
    }
    // `getLastDamageSource` forgets after 40 ticks.
    let burnt = m.last_damage.is_some_and(|d| d.kind.is_fire()) && cx.tick.saturating_sub(m.last_damage_tick) <= 40;
    if m.rng.float() < 0.15 && (m.on_fire() || burnt) && !m.has_effect(effect::FIRE_RESISTANCE) {
        return Some("fire_resistance");
    }
    if m.rng.float() < 0.05 && m.health < m.max_health() {
        return Some("healing");
    }
    if m.rng.float() < 0.5 && !m.has_effect(effect::SPEED) {
        if let Some(t) = m.target.and_then(|t| cx.scene.get(t)) {
            if m.dist_sqr(t.pos) > 121.0 {
                return Some("swiftness");
            }
        }
    }
    None
}

impl Behavior for Witch {
    fn create(&self, m: &mut Mob) {
        using_time(m);
    }
    fn goals(&self, m: &mut Mob) {
        super::raider::patrol_goals(m);
        let float = Float::new(m);
        m.ai.goals.add(1, float);
        m.ai.goals.add(2, RangedAttack::new(1.0, 60, 60, 10.0));
        m.ai.goals.add(2, RandomStroll::avoiding_water(1.0));
        m.ai.goals.add(3, LookAtPlayer::new(LookTarget::Player, 8.0));
        m.ai.goals.add(3, RandomLookAround::new());
        m.ai.targets.add(1, HurtByTarget::new().ignoring(|t| TYPES[t as usize].is_a(base::RAIDER)));
        let raider = |_: &Mob, _: &Cx, e: &Ent| TYPES[e.ty as usize].is_a(base::RAIDER);
        let healable = |m: &Mob, cx: &Cx, e: &Ent| super::raider::has_active_raid(m, cx) && e.ty != ty::WITCH;
        m.ai.targets.add(2, HealRaiders(NearestAttackableTarget::of(raider, true).only(Kinds::Is(base::RAIDER)).selector(healable).interval(0)));
        m.ai.targets.add(3, AttackPlayers(NearestAttackableTarget::players(true)));
    }
    /// `Raider.finalizeSpawn`: a witch that spawns naturally never joins a raid; it may
    /// lead a patrol like any raider.
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut super::super::spawn::Group) {
        super::raider::finalize(m, m.spawn_reason);
        super::super::spawn::finalize_base(m, cx, group);
    }
    fn remove_when_far_away(&self, m: &Mob, dist_sqr: f64) -> bool {
        super::raider::remove_when_far_away(m, dist_sqr)
    }
    fn requires_persistence(&self, m: &Mob) -> bool {
        super::raider::requires_persistence(m)
    }
    /// `Raider.updateNoActionTime`: raiders grow idle twice as fast, in any light.
    fn update_no_action_time(&self, m: &mut Mob, _cx: &Cx) {
        m.no_action_time += 2;
    }
    /// `aiStep`, before the living step: drinking and reaching for potions.
    fn pre_ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        if !m.alive() {
            return;
        }
        *heal_cooldown(m) -= 1;
        if is_drinking(m) {
            let left = *using_time(m);
            *using_time(m) -= 1;
            if left <= 0 {
                m.data.set_bool(meta::WITCH_USING_ITEM, false);
                let item = std::mem::take(&mut m.equipment[slot::MAINHAND]);
                m.equipment_dirty = true;
                if item_id("potion") == Some(item.id) {
                    if let Some(contents) = item.component("potion_contents") {
                        let scale = match item.component("potion_duration_scale") {
                            Some(Tag::Float(f)) => *f,
                            _ => 1.0,
                        };
                        for e in potion_effects(Some(contents), scale) {
                            combat::add_effect(m, e);
                        }
                    }
                }
                cx.push(Action::GameEvent { event: crate::game::gameevent::GameEvent::Drink, pos: m.pos, by: Some(m.id), state: None });
                m.attrs.remove_modifier(attr::MOVEMENT_SPEED, DRINKING);
            }
        } else if let Some(potion) = pick_potion(m, cx) {
            m.equipment[slot::MAINHAND] = potion_item("potion", potion);
            m.equipment_dirty = true;
            *using_time(m) = DRINK_TIME;
            m.data.set_bool(meta::WITCH_USING_ITEM, true);
            let pitch = 0.8 + m.rng.float() * 0.4;
            if !m.silent {
                cx.push(own_sound(m, "entity.witch.drink", "drink", 1.0, pitch));
            }
            m.attrs.remove_modifier(attr::MOVEMENT_SPEED, DRINKING);
            m.attrs.set_transient(attr::MOVEMENT_SPEED, DRINKING, -0.25, 0);
        }
        // Witch particles above the hat, now and then (clients draw them).
        if m.rng.float() < 7.5e-4 {
            cx.push(Action::EntityEvent { id: m.id, event: 15 });
        }
        super::raider::pre_ai_step(m, cx);
    }
    /// `getDamageAfterMagicAbsorb`: its own potions do nothing to it, and magic
    /// (`#witch_resistant_to`) only 15% of the harm.
    fn magic_absorb(&self, m: &Mob, d: &Damage, mut dmg: f32) -> f32 {
        if d.attacker == Some(m.id) {
            dmg = 0.0;
        }
        if d.kind.witch_resistant() {
            dmg *= 0.15;
        }
        dmg
    }
    fn perform_ranged_attack(&self, m: &mut Mob, cx: &mut Cx, target: i32, _power: f32) {
        if is_drinking(m) {
            return;
        }
        let Some(t) = cx.scene.get(target).cloned() else { return };
        let xd = t.pos[0] + t.vel[0] - m.pos[0];
        let yd = t.eye()[1] - 1.1_f32 as f64 - m.pos[1];
        let zd = t.pos[2] + t.vel[2] - m.pos[2];
        let dist = (xd * xd + zd * zd).sqrt();
        let mut potion = "harming";
        if TYPES[t.ty as usize].is_a(base::RAIDER) {
            potion = if t.health <= 4.0 { "healing" } else { "regeneration" };
            m.set_target(None);
        } else if dist >= 8.0 && !t.has_effect(effect::SLOWNESS) {
            potion = "slowness";
        } else if t.health >= 8.0 && !t.has_effect(effect::POISON) {
            potion = "poison";
        } else if dist <= 3.0 && !t.has_effect(effect::WEAKNESS) && m.rng.float() < 0.25 {
            potion = "weakness";
        }
        let mut thrown = pj::from_shooter(ty::SPLASH_POTION, &pj::Shooter::of_mob(m), potion_item("splash_potion", potion), None);
        pj::shoot(&mut thrown, [xd, yd + dist * 0.2, zd], if dist <= 2.0 { 0.45 } else { 0.75 }, 8.0);
        cx.push(Action::Spawn(Spawned(Box::new(thrown))));
        let pitch = 0.8 + m.rng.float() * 0.4;
        if !m.silent {
            cx.push(own_sound(m, "entity.witch.throw", "throw", 1.0, pitch));
        }
    }
}
