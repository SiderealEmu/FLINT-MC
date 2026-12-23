//! Spiders and cave spiders (vanilla `Spider`, `CaveSpider`): they climb walls, walk through
//! cobwebs, keep away from armadillos, leap at their target, and hunt players and iron golems
//! in the dark (bright light makes them lose interest now and then). On hard difficulty a
//! spawning group may share a lasting effect (speed, strength, regeneration or invisibility),
//! and one spider in a hundred spawns with a skeleton riding it. Cave spiders poison what
//! they bite and skip all of the spawn extras.

use crate::game::mob::scene::Kinds;
use super::super::difficulty;
use super::super::goals::basic::{Float, LookAtPlayer, LookTarget, RandomLookAround, RandomStroll};
use super::super::goals::combat::{AvoidEntity, LeapAtTarget, MeleeAttack};
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget};
use super::super::nav::NavKind;
use super::super::scene::Ent;
use super::super::spawn::{self, Group};
use super::super::types_gen::{id as ty, meta};
use super::super::{Cx, Difficulty, Jockey, Mob, OnHit, SpawnReason, combat};
use super::Behavior;
use crate::game::effect::{self, Effect};

pub struct Spider {
    cave: bool,
}

pub static SPIDER: Spider = Spider { cave: false };
pub static CAVE_SPIDER: Spider = Spider { cave: true };

/// `Spider.isClimbing`.
pub fn is_climbing(m: &Mob) -> bool {
    m.data.byte(meta::SPIDER_FLAGS) & 1 != 0
}

/// `Spider.setClimbing`.
pub fn set_climbing(m: &mut Mob, on: bool) {
    let f = m.data.byte(meta::SPIDER_FLAGS);
    m.data.set_byte(meta::SPIDER_FLAGS, if on { f | 1 } else { f & !1 });
}

fn calm_armadillo(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::ARMADILLO && !e.has(Ent::SCARED)
}
fn iron_golem(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::IRON_GOLEM
}

/// `SpiderEffectsGroupData.setRandomEffect`.
fn random_effect(m: &mut Mob) -> u8 {
    match m.rng.int(5) {
        0 | 1 => effect::SPEED,
        2 => effect::STRENGTH,
        3 => effect::REGENERATION,
        _ => effect::INVISIBILITY,
    }
}

impl Behavior for Spider {
    fn nav_kind(&self, _m: &Mob) -> NavKind {
        NavKind::WallClimber
    }
    fn climbing(&self, m: &Mob) -> Option<bool> {
        Some(is_climbing(m))
    }
    fn goals(&self, m: &mut Mob) {
        let float = Float::new(m);
        m.ai.goals.add(1, float);
        m.ai.goals.add(2, AvoidEntity::new(calm_armadillo, 6.0, 1.0, 1.2).only(Kinds::One(ty::ARMADILLO)));
        m.ai.goals.add(3, LeapAtTarget::new(0.4));
        m.ai.goals.add(4, MeleeAttack::new(1.0, true).spider());
        m.ai.goals.add(5, RandomStroll::avoiding_water(0.8));
        m.ai.goals.add(6, LookAtPlayer::new(LookTarget::Player, 8.0));
        m.ai.goals.add(6, RandomLookAround::new());
        m.ai.targets.add(1, HurtByTarget::new());
        m.ai.targets.add(2, NearestAttackableTarget::players(true).dark_only());
        m.ai.targets.add(3, NearestAttackableTarget::of(iron_golem, true).only(Kinds::One(ty::IRON_GOLEM)).dark_only());
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        // CaveSpider.finalizeSpawn returns the group data untouched, without the Mob part.
        if self.cave {
            return;
        }
        spawn::finalize_base(m, cx, group);
        if m.rng.int(100) == 0 {
            // A new skeleton (spawn reason JOCKEY) that rides the spider.
            let mut s = Mob::new(ty::SKELETON, 0, m.pos, SpawnReason::Jockey);
            (s.yaw, s.head_yaw, s.body_yaw) = (m.yaw, m.yaw, m.yaw);
            let b = s.b;
            b.finalize_spawn(&mut s, cx, &mut Group::default());
            m.jockey = Some(Jockey::Carry(Box::new(s)));
        }
        if !group.started {
            // A new SpiderEffectsGroupData: the group's effect (if any) is `variant` - 1.
            *group = Group { started: true, ..Group::default() };
            if cx.difficulty == Difficulty::Hard && m.rng.float() < 0.1 * difficulty::at(cx, m.block_pos()).special() {
                group.variant = random_effect(m) as i32 + 1;
            }
        }
        if group.variant > 0 {
            combat::add_effect(m, Effect::new((group.variant - 1) as u8, -1, 0));
        }
    }
    fn vehicle_point(&self, m: &Mob, vehicle_width: f64) -> [f64; 3] {
        if vehicle_width <= m.width() { [0.0, if self.cave { 0.21875 } else { 0.3125 } * m.scale(), 0.0] } else { super::super::ride::default_vehicle_point(m) }
    }
    fn do_hurt_target(&self, m: &mut Mob, cx: &mut Cx, target: i32) {
        let mut on_hit = OnHit::default();
        if self.cave && cx.scene.get(target).is_some_and(|e| e.living()) {
            let secs = match cx.difficulty {
                Difficulty::Normal => 7,
                Difficulty::Hard => 15,
                _ => 0,
            };
            if secs > 0 {
                on_hit.effect = Some(Effect::new(effect::POISON, secs * 20, 0));
            }
        }
        combat::do_hurt_target_then(m, cx, target, on_hit);
    }
    fn tick(&self, m: &mut Mob, _cx: &mut Cx) {
        set_climbing(m, m.h_collision);
    }
}
