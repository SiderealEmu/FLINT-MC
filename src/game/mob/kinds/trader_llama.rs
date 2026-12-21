//! Trader llamas (vanilla `TraderLlama`): the two llamas a wandering trader brings on
//! leads. They leave with it: while it holds them their despawn delay is the trader's
//! less one, and on their own it counts down from 47999, unless they are tamed, held by
//! someone else, ridden by one player, age-locked or kept by a name. They panic harder
//! than other llamas. What every llama does (spitting, caravans, chests, riding and
//! taming) comes with llamas themselves; until then these walk like other animals, and
//! the llamas' own guarding of the trader (`TraderLlamaDefendWanderingTraderGoal`) and
//! their dislike of zombies and illagers have nothing to attack with.

use super::super::goals::basic::{Float, LookAtPlayer, LookTarget, Panic, RandomLookAround, RandomStroll};
use super::super::leash;
use super::super::spawn::{self, Group};
use super::super::types_gen::meta;
use super::super::{Cx, Mob, SpawnReason};
use super::Behavior;
use crate::game::mob::data::Value;
use crate::nbt::{Compound, Tag};

/// `DEFAULT_DESPAWN_DELAY`.
const DESPAWN_DELAY: i32 = 47999;

fn delay(m: &mut Mob) -> &mut i32 {
    if !matches!(m.kind, super::Kind::TraderLlama { .. }) {
        m.kind = super::Kind::TraderLlama { despawn_delay: DESPAWN_DELAY };
    }
    match &mut m.kind {
        super::Kind::TraderLlama { despawn_delay } => despawn_delay,
        _ => unreachable!(),
    }
}

/// `AbstractHorse.isTamed`.
fn tamed(m: &Mob) -> bool {
    m.data.byte(meta::ABSTRACT_HORSE_ID_FLAGS) & 2 != 0
}

/// The wandering trader holding its lead, if one does (`isLeashedToWanderingTrader`).
fn trader(m: &Mob, cx: &Cx) -> Option<i32> {
    let h = m.leash.as_ref().and_then(|l| l.holder())?;
    cx.scene.trader_despawn_delay(h).map(|_| h)
}

/// `maybeDespawn` with `canDespawn`.
fn maybe_despawn(m: &mut Mob, cx: &mut Cx) {
    let held_by_trader = trader(m, cx);
    let held_by_other = m.leash.is_some() && held_by_trader.is_none();
    let one_player_rider = m.passengers.len() == 1 && m.passengers.first().is_some_and(|&p| cx.scene.get(p).is_some_and(|e| e.player));
    let age_locked = m.data.bool(meta::AGEABLE_MOB_AGE_LOCKED);
    if tamed(m) || held_by_other || one_player_rider || age_locked || m.persistent {
        return;
    }
    let next = match held_by_trader.and_then(|t| cx.scene.trader_despawn_delay(t)) {
        Some(d) => d - 1,
        None => *delay(m) - 1,
    };
    *delay(m) = next;
    if next <= 0 {
        // `removeLeash`, then `discard`: the lead goes with it.
        leash::drop(m, cx, false);
        m.removed = true;
    }
}

pub struct TraderLlama;
pub static TRADER_LLAMA: TraderLlama = TraderLlama;

impl Behavior for TraderLlama {
    fn create(&self, m: &mut Mob) {
        delay(m);
    }
    /// The goals other animals have, with `TraderLlama`'s harder panic first.
    fn goals(&self, m: &mut Mob) {
        let float = Float::new(m);
        m.ai.goals.add(0, float);
        m.ai.goals.add(1, Panic::new(2.0));
        m.ai.goals.add(3, Panic::new(1.2));
        m.ai.goals.add(7, RandomStroll::avoiding_water(0.7));
        m.ai.goals.add(8, LookAtPlayer::new(LookTarget::Player, 6.0));
        m.ai.goals.add(9, RandomLookAround::new());
    }
    /// `TraderLlama.finalizeSpawn` (one the spawner brings is grown) and
    /// `Llama.finalizeSpawn`: a random strength and coat.
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if m.spawn_reason == SpawnReason::Event {
            m.set_baby_age(0);
        }
        if !group.started {
            *group = Group::ageable(false, 0.05);
        }
        let most = if m.rng.float() < 0.04 { 5 } else { 3 };
        let strength = 1 + m.rng.int(most);
        m.data.set(meta::LLAMA_STRENGTH, Value::Int(strength));
        let variant = m.rng.int(4);
        m.data.set(meta::LLAMA_VARIANT, Value::Int(variant));
        spawn::finalize_base(m, cx, group);
    }
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        maybe_despawn(m, cx);
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        let d = match m.kind {
            super::Kind::TraderLlama { despawn_delay } => despawn_delay,
            _ => DESPAWN_DELAY,
        };
        c.insert("DespawnDelay", Tag::Int(d));
        c.insert("Strength", Tag::Int(m.data.int(meta::LLAMA_STRENGTH)));
        c.insert("Variant", Tag::Int(m.data.int(meta::LLAMA_VARIANT)));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        *delay(m) = c.int("DespawnDelay").map_or(DESPAWN_DELAY, |d| d as i32);
        if let Some(s) = c.int("Strength") {
            m.data.set(meta::LLAMA_STRENGTH, Value::Int((s as i32).clamp(1, 5)));
        }
        if let Some(v) = c.int("Variant") {
            m.data.set(meta::LLAMA_VARIANT, Value::Int((v as i32).clamp(0, 3)));
        }
    }
}
