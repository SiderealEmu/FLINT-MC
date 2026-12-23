//! What piglins and piglin brutes share (vanilla `AbstractPiglin`, and the anger half of
//! `PiglinAi` that both use).
//!
//! - They open doors, keep away from fire and may pick things up.
//! - Outside the Nether they shake, and after fifteen seconds turn into zombified piglins
//!   that keep what they held.
//! - Anger: the one that hurt a piglin is remembered by its UUID for thirty seconds
//!   (ANGRY_AT), and every grown piglin near it is told. The others hear it when the tick's
//!   actions are applied (`Action::Tell`).

use super::super::blocks::PathType;
use super::super::brain::{Activity, Mem, Val, sense, tasks};
use super::super::convert::{self, Params};
use super::super::scene::Ent;
use super::super::types_gen::{id as ty, meta};
use super::super::{Action, Cx, Difficulty, Mob, combat, own};
use super::Kind;
use crate::game::effect::{self, Effect};
use crate::game::envattr::Attr;
use crate::nbt::{Compound, Tag};

/// `CONVERSION_TIME`: ticks outside the Nether before it becomes a zombified piglin.
pub const CONVERSION_TIME: i32 = 300;

/// `ANGER_DURATION`: how long ANGRY_AT lasts unless it is renewed.
const ANGER_DURATION: i64 = 600;

/// The state every piglin keeps.
#[derive(Clone, Debug, Default)]
pub struct Base {
    /// "TimeInOverworld": ticks spent where piglins zombify.
    pub time_in_overworld: i32,
    /// `isConverting`, as of its last AI tick.
    pub converting: bool,
}

fn base(m: &mut Mob) -> &mut Base {
    if !matches!(m.kind, Kind::PiglinBrute(_) | Kind::Piglin(_)) {
        m.kind = if m.ty == ty::PIGLIN { Kind::Piglin(Box::default()) } else { Kind::PiglinBrute(Base::default()) };
    }
    match &mut m.kind {
        Kind::PiglinBrute(b) => b,
        Kind::Piglin(s) => &mut s.base,
        _ => unreachable!(),
    }
}

fn base_of(m: &Mob) -> Base {
    match &m.kind {
        Kind::PiglinBrute(b) => b.clone(),
        Kind::Piglin(s) => s.base.clone(),
        _ => Base::default(),
    }
}

/// The `AbstractPiglin` constructor: picks up loot, opens doors, walks around fire.
pub fn create(m: &mut Mob) {
    base(m);
    m.can_pick_up_loot = true;
    m.ai.nav.can_open_doors = true;
    m.ai.set_malus(PathType::FireInNeighbor, 16.0);
    m.ai.set_malus(PathType::Fire, -1.0);
}

pub fn immune_to_zombification(m: &Mob) -> bool {
    m.data.bool(meta::ABSTRACT_PIGLIN_IMMUNE_TO_ZOMBIFICATION)
}

/// `isConverting`: not immune, thinking, and somewhere piglins zombify.
pub fn is_converting(m: &Mob, cx: &Cx) -> bool {
    own::turns(m) && !immune_to_zombification(m) && !m.no_ai && cx.env(Attr::PIGLINS_ZOMBIFY, m.pos).as_bool()
}

/// `isConverting` as of the mob's last AI tick (for code that has no `Cx`).
pub fn converting(m: &Mob) -> bool {
    base_of(m).converting
}

/// The first half of `customServerAiStep`: note whether it is converting, and shake.
pub fn before_brain(m: &mut Mob, cx: &Cx) {
    let converting = is_converting(m, cx);
    base(m).converting = converting;
    m.data.set_shaking(converting);
}

/// The second half of `AbstractPiglin.customServerAiStep`: count the time outside the
/// Nether. True once it has been there more than fifteen seconds.
pub fn conversion_due(m: &mut Mob) -> bool {
    let b = base(m);
    b.time_in_overworld = if b.converting { b.time_in_overworld + 1 } else { 0 };
    b.time_in_overworld > CONVERSION_TIME
}

/// `playConvertedSound` and `AbstractPiglin.finishConversion`: a zombified piglin takes its
/// place, dizzy for ten seconds, with everything the piglin held.
pub fn finish_conversion(m: &mut Mob, cx: &mut Cx, converted_sound: (&'static str, &'static str)) {
    if cx.difficulty != Difficulty::Peaceful {
        let (v, p) = (m.b.sound_volume(m), combat::voice_pitch(m));
        combat::mob_sound(m, cx, converted_sound.0, converted_sound.1, v, p);
    }
    let mut z = convert::single(m, ty::ZOMBIFIED_PIGLIN, Params { keep_equipment: true, preserve_loot: true });
    combat::add_effect(&mut z, Effect::new(effect::NAUSEA, 200, 0));
    convert::finish(m, cx, z);
}

/// Both halves for a piglin with nothing of its own to do first.
pub fn conversion_tick(m: &mut Mob, cx: &mut Cx, converted_sound: (&'static str, &'static str)) {
    if conversion_due(m) && convert::may(m, cx) {
        finish_conversion(m, cx, converted_sound);
    }
}

pub fn save(m: &Mob, c: &mut Compound) {
    c.insert("IsImmuneToZombification", Tag::Byte(immune_to_zombification(m) as i8));
    c.insert("TimeInOverworld", Tag::Int(base_of(m).time_in_overworld));
}

pub fn load(m: &mut Mob, c: &Compound) {
    m.can_pick_up_loot = c.int("CanPickUpLoot").is_none_or(|v| v != 0);
    m.data.set_bool(meta::ABSTRACT_PIGLIN_IMMUNE_TO_ZOMBIFICATION, c.int("IsImmuneToZombification").unwrap_or(0) != 0);
    base(m).time_in_overworld = c.int("TimeInOverworld").unwrap_or(0) as i32;
}

// ----- the piglins around -----

/// An `AbstractPiglin`.
pub fn is_piglin(e: &Ent) -> bool {
    e.ty == ty::PIGLIN || e.ty == ty::PIGLIN_BRUTE
}

/// `PiglinAi.findNearbyAdultPiglins`: the grown piglins and brutes among the living
/// things near the mob, seen or not, nearest first.
pub fn find_nearby_adult_piglins(m: &Mob, cx: &Cx) -> Vec<i32> {
    let near = m.ai.mind.entities(Mem::NearestLivingEntities);
    near.iter().copied().filter(|&id| cx.scene.get(id).is_some_and(|e| is_piglin(e) && !e.has(Ent::BABY))).collect()
}

/// `canHunt`: brutes never hunt hoglins, and a piglin may be told not to ("CannotHunt").
pub fn can_hunt(m: &Mob) -> bool {
    matches!(&m.kind, Kind::Piglin(s) if !s.cannot_hunt)
}

// ----- anger (PiglinAi) -----

/// `getAngerTarget`: the living thing ANGRY_AT names, if it is in this world.
pub fn anger_target<'a>(m: &Mob, cx: &'a Cx) -> Option<&'a Ent> {
    tasks::living_by_uuid_memory(m, cx, Mem::AngryAt)
}

/// `PiglinAi.setAngerTarget`: angry at it for thirty seconds, if it may be attacked at all
/// (seen or not). A hunting piglin angry at a hoglin has had its hunt; with the
/// universal_anger rule, anger at a player is anger at all of them.
pub fn set_anger_target(m: &mut Mob, cx: &Cx, target: &Ent) {
    if !sense::attackable_unseen(m, cx, target) {
        return;
    }
    m.ai.mind.erase(Mem::CantReachWalkTargetSince);
    m.ai.mind.set_for(Mem::AngryAt, Val::Uuid(target.uuid), ANGER_DURATION);
    if target.ty == ty::HOGLIN && can_hunt(m) {
        // `dontKillAnyMoreHoglinsForAWhile`: 30 to 120 seconds.
        let ttl = m.rng.range(600, 2400) as i64;
        m.ai.mind.set_for(Mem::HuntedRecently, Val::Bool(true), ttl);
    }
    if target.player && cx.universal_anger {
        m.ai.mind.set_for(Mem::UniversalAnger, Val::Bool(true), ANGER_DURATION);
    }
}

/// `setAngerTargetIfCloserThanCurrent`.
fn set_anger_target_if_closer(m: &mut Mob, cx: &Cx, new_target: &Ent) {
    let current = anger_target(m, cx);
    let nearest = match current {
        Some(cur) if tasks::nearest_of(m, cur, new_target) == cur.id => cur,
        _ => new_target,
    };
    if current.is_none_or(|cur| cur.id != nearest.id) {
        set_anger_target(m, cx, nearest);
    }
}

/// What a piglin does when one near it says who to be angry at (`broadcastAngerTarget`):
/// never a hoglin for a piglin that does not hunt, nor a hoglin that may not be hunted.
fn told_anger_target(m: &mut Mob, cx: &mut Cx, about: i32) {
    let Some(target) = cx.scene.get(about) else { return };
    if target.ty == ty::HOGLIN && (!can_hunt(m) || target.has(Ent::NOT_HUNTABLE)) {
        return;
    }
    set_anger_target_if_closer(m, cx, target);
}

/// What a piglin does when one near it spreads anger at all players
/// (`broadcastUniversalAnger`): angry at the nearest player it sees and may attack.
fn told_universal_anger(m: &mut Mob, cx: &mut Cx, _about: i32) {
    if let Some(p) = m.ai.mind.entity(Mem::NearestVisibleAttackablePlayer).and_then(|id| cx.scene.get(id)) {
        set_anger_target(m, cx, p);
    }
}

/// `broadcastAngerTarget`: every grown piglin near this one hears who to be angry at.
pub fn broadcast_anger_target(m: &Mob, cx: &mut Cx, target: &Ent) {
    for &id in m.ai.mind.entities(Mem::NearbyAdultPiglins) {
        cx.push(Action::Tell { id, about: target.id, f: told_anger_target });
    }
}

/// `broadcastUniversalAnger`.
pub fn broadcast_universal_anger(m: &Mob, cx: &mut Cx) {
    for &id in m.ai.mind.entities(Mem::NearbyAdultPiglins) {
        cx.push(Action::Tell { id, about: 0, f: told_universal_anger });
    }
}

/// `PiglinAi.maybeRetaliate`: angry at whoever hurt it, and so are the piglins near it,
/// unless it is fleeing, may not attack the attacker, or that one is much further away
/// than the one it already fights. With the universal_anger rule a player's hit makes
/// them angry at the nearest player each of them sees.
pub fn maybe_retaliate(m: &mut Mob, cx: &mut Cx, attacker: &Ent) {
    if m.ai.mind.is_active(Activity::Avoid) || !sense::attackable_unseen(m, cx, attacker) || tasks::other_target_much_further(m, cx, attacker, 4.0) {
        return;
    }
    if attacker.player && cx.universal_anger {
        let nearest = m.ai.mind.entity(Mem::NearestVisibleAttackablePlayer).and_then(|id| cx.scene.get(id));
        set_anger_target(m, cx, nearest.unwrap_or(attacker));
        broadcast_universal_anger(m, cx);
    } else {
        set_anger_target(m, cx, attacker);
        broadcast_anger_target(m, cx, attacker);
    }
}
