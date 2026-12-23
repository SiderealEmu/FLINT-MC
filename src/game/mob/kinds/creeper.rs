//! Creepers (vanilla `Creeper`, `SwellGoal`): they stalk players, hiss and swell when close,
//! and blow up after 30 ticks of swelling (shrinking back when the player gets away or out
//! of sight). Flint and steel or a fire charge lights one for good; lightning charges it,
//! doubling the blast, and what a charged creeper kills drops its head. Creepers keep away
//! from cats and ocelots, swell a little from falls, and leave a cloud of their effects.

use crate::game::mob::scene::Kinds;
use super::super::goal::{Goal, flag};
use super::super::goals::basic::{Float, LookAtPlayer, LookTarget, RandomLookAround, RandomStroll};
use super::super::goals::combat::{AvoidEntity, MeleeAttack};
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget};
use super::super::goals::{line_of_sight, nav_of};
use super::super::scene::Ent;
use super::super::types_gen::{id as ty, meta};
use super::super::{Action, Cx, Mob, Spawned, cloud};
use super::{Behavior, Interact, Kind};
use crate::game::ItemStack;
use crate::goal_any;
use crate::nbt::{Compound, Tag};

pub struct Creeper;

pub static CREEPER: Creeper = Creeper;

const DEFAULT_MAX_SWELL: i32 = 30;
const DEFAULT_RADIUS: i32 = 3;

/// (swell, old swell, max swell, radius, dropped skulls).
fn state(m: &mut Mob) -> (&mut i32, &mut i32, &mut i32, &mut i32, &mut bool) {
    if !matches!(m.kind, Kind::Creeper { .. }) {
        m.kind = Kind::Creeper { swell: 0, old_swell: 0, max_swell: DEFAULT_MAX_SWELL, radius: DEFAULT_RADIUS, dropped_skulls: false };
    }
    match &mut m.kind {
        Kind::Creeper { swell, old_swell, max_swell, radius, dropped_skulls } => (swell, old_swell, max_swell, radius, dropped_skulls),
        _ => unreachable!(),
    }
}

/// `getSwellDir`: 1 while swelling, -1 while shrinking back.
pub fn swell_dir(m: &Mob) -> i32 {
    m.data.int(meta::CREEPER_SWELL_DIR)
}
pub fn set_swell_dir(m: &mut Mob, dir: i32) {
    m.data.set_int(meta::CREEPER_SWELL_DIR, dir);
}
pub fn is_powered(m: &Mob) -> bool {
    m.data.bool(meta::CREEPER_IS_POWERED)
}
pub fn is_ignited(m: &Mob) -> bool {
    m.data.bool(meta::CREEPER_IS_IGNITED)
}
/// `ignite`: lit for good (flint and steel, fire charges).
/// Flint and steel and fire charges set one off (`creeper_igniters`).
pub fn lights(item: &ItemStack) -> bool {
    !item.is_empty() && crate::data::items::tags().item("creeper_igniters").is_some_and(|t| t.contains(item.id))
}
pub fn ignite(m: &mut Mob) {
    m.data.set_bool(meta::CREEPER_IS_IGNITED, true);
}
/// The current swell (0 to the fuse length).
pub fn swell(m: &mut Mob) -> i32 {
    *state(m).0
}

fn cat(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::CAT
}
fn ocelot(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::OCELOT
}

/// `explodeCreeper`: the blast (doubled when charged; it breaks blocks under the mob griefing
/// rule), the effects cloud, and the creeper is gone without dying.
fn explode(m: &mut Mob, cx: &mut Cx) {
    let radius = *state(m).3;
    let power = radius as f32 * if is_powered(m) { 2.0 } else { 1.0 };
    m.dead = true;
    cx.push(Action::Explode { pos: m.pos, power, fire: false, griefing: true, by: Some(m.id) });
    if !m.effects.is_empty() {
        cx.push(Action::Spawn(Spawned(Box::new(cloud::creeper(m.pos, &m.effects)))));
    }
    super::super::combat::effects_end(m, cx);
    cx.push(Action::Remove(m.id));
}

/// `SwellGoal`: swell while the target is within 3 blocks when it starts, keep swelling
/// while it stays within 7 and in sight, else shrink back.
#[derive(Clone)]
pub struct Swell {
    target: Option<i32>,
}

impl Goal for Swell {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let near = m.target.and_then(|t| cx.scene.get(t)).is_some_and(|t| m.dist_sqr(t.pos) < 9.0);
        swell_dir(m) > 0 || near
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        nav_of(m).stop();
        self.target = m.target;
    }
    fn stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.target = None;
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let dir = match self.target.and_then(|t| cx.scene.get(t)).cloned() {
            Some(t) if m.dist_sqr(t.pos) <= 49.0 && line_of_sight(m, cx, &t) => 1,
            _ => -1,
        };
        set_swell_dir(m, dir);
    }
    goal_any!();
}

impl Behavior for Creeper {
    fn create(&self, m: &mut Mob) {
        set_swell_dir(m, -1);
        state(m);
    }
    fn goals(&self, m: &mut Mob) {
        let float = Float::new(m);
        m.ai.goals.add(1, float);
        m.ai.goals.add(2, Swell { target: None });
        m.ai.goals.add(3, AvoidEntity::new(ocelot, 6.0, 1.0, 1.2).only(Kinds::One(ty::OCELOT)));
        m.ai.goals.add(3, AvoidEntity::new(cat, 6.0, 1.0, 1.2).only(Kinds::One(ty::CAT)));
        m.ai.goals.add(4, MeleeAttack::new(1.0, false));
        m.ai.goals.add(5, RandomStroll::avoiding_water(0.8));
        m.ai.goals.add(6, LookAtPlayer::new(LookTarget::Player, 8.0));
        m.ai.goals.add(6, RandomLookAround::new());
        m.ai.targets.add(1, NearestAttackableTarget::players(true));
        m.ai.targets.add(2, HurtByTarget::new());
    }
    fn pre_tick(&self, m: &mut Mob, cx: &mut Cx) {
        if !m.alive() {
            return;
        }
        let (swell, old, _, _, _) = state(m);
        *old = *swell;
        if is_ignited(m) {
            set_swell_dir(m, 1);
        }
        let dir = swell_dir(m);
        if dir > 0 && *state(m).0 == 0 {
            let a = super::own_sound(m, "entity.creeper.primed", "fuse", 1.0, 0.5);
            cx.push(a);
            cx.push(Action::GameEvent { event: crate::game::gameevent::GameEvent::PrimeFuse, pos: m.pos, by: Some(m.id), state: None });
        }
        let (swell, _, max, _, _) = state(m);
        *swell = (*swell + dir).max(0);
        if *swell >= *max {
            *swell = *max;
            explode(m, cx);
        }
    }
    fn max_fall_distance(&self, m: &Mob, _difficulty: super::super::Difficulty) -> i32 {
        // getComfortableFallDistance: floor(allowed damage + 3).
        if m.target.is_none() { 3 } else { (m.health - 1.0 + 3.0).floor() as i32 }
    }
    fn fell(&self, m: &mut Mob, fall_distance: f64) {
        let (swell, _, max, _, _) = state(m);
        *swell += (fall_distance * 1.5) as i32;
        if *swell > *max - 5 {
            *swell = *max - 5;
        }
    }
    fn do_hurt_target(&self, _m: &mut Mob, _cx: &mut Cx, _target: i32) {
        // Creepers only explode: a "hit" does nothing.
    }
    fn thunder_hit(&self, m: &mut Mob, _cx: &mut Cx, _bolt: i32) -> bool {
        m.data.set_bool(meta::CREEPER_IS_POWERED, true);
        false
    }
    fn can_attack(&self, _m: &Mob, target: &Ent) -> bool {
        // Creeper.setTarget ignores goats.
        target.ty != ty::GOAT
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if !lights(item) {
            return Interact::Pass;
        }
        let fire_charge = item.info().name == "fire_charge";
        let (java, bedrock) = if fire_charge { ("item.firecharge.use", "") } else { ("item.flintandsteel.use", "ignite") };
        let pitch = m.rng.float() * 0.4 + 0.8;
        cx.push(Action::SoundExcept { except: player.id, java, bedrock, pos: m.pos, volume: 1.0, pitch });
        ignite(m);
        if item.is_damageable() {
            Interact::Damage(1)
        } else {
            let mut left = item.clone();
            left.shrink(1);
            Interact::Consume(left)
        }
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        let (max, radius) = match &m.kind {
            Kind::Creeper { max_swell, radius, .. } => (*max_swell, *radius),
            _ => (DEFAULT_MAX_SWELL, DEFAULT_RADIUS),
        };
        c.insert("powered", Tag::Byte(is_powered(m) as i8));
        c.insert("Fuse", Tag::Short(max as i16));
        c.insert("ExplosionRadius", Tag::Byte(radius as i8));
        c.insert("ignited", Tag::Byte(is_ignited(m) as i8));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        m.data.set_bool(meta::CREEPER_IS_POWERED, c.int("powered").unwrap_or(0) != 0);
        let fuse = c.int("Fuse").map_or(DEFAULT_MAX_SWELL, |v| v as i16 as i32);
        let r = c.int("ExplosionRadius").map_or(DEFAULT_RADIUS, |v| v as i8 as i32);
        let (_, _, max, radius, _) = state(m);
        *max = fuse;
        *radius = r;
        if c.int("ignited").unwrap_or(0) != 0 {
            ignite(m);
        }
    }
}
