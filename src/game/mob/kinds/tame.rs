//! `TamableAnimal` and `NeutralMob`: owners, sitting, teleporting to the owner, feeding,
//! and anger that outlasts the fight.

use super::Interact;
use crate::game::mob::goals::nav_of;
use super::animal::use_item;
use crate::game::ItemStack;
use crate::game::mob::blocks::PathType;
use crate::game::mob::scene::Ent;
use crate::game::mob::{Action, Cx, Difficulty, Mob, motion, teleport};
use uuid::Uuid;

/// `TamableAnimal.TELEPORT_WHEN_DISTANCE_IS_SQ`.
pub const TELEPORT_DISTANCE_SQ: f64 = 144.0;

/// The owner, if it is in this world (a player or a mob).
pub fn owner<'a>(m: &Mob, cx: &'a Cx) -> Option<&'a Ent> {
    m.owner.and_then(|u| cx.scene.by_uuid(u))
}

/// `TamableAnimal.tame`: tamed by a player (the type's side effects included).
pub fn tame(m: &mut Mob, player: Uuid) {
    m.set_owner(Some(player));
    let b = m.b;
    b.apply_taming_side_effects(m);
}

/// `unableToMoveToOwner`: sitting, riding, leashed, or the owner is a spectator.
pub fn unable_to_move_to_owner(m: &Mob, cx: &Cx) -> bool {
    m.sitting || m.vehicle.is_some() || m.leash.is_some() || owner(m, cx).is_some_and(|o| o.has(Ent::SPECTATOR))
}

/// `shouldTryTeleportToOwner`: 12 or more blocks away (same dimension: the scene is one).
pub fn should_try_teleport(m: &Mob, cx: &Cx) -> bool {
    owner(m, cx).is_some_and(|o| m.dist_sqr(o.pos) >= TELEPORT_DISTANCE_SQ)
}

/// `tryToTeleportToOwner`: up to ten tries at a spot 2 to 3 blocks from the owner.
pub fn try_teleport_to_owner(m: &mut Mob, cx: &mut Cx) {
    let Some(o) = owner(m, cx) else { return };
    let to = o.pos;
    teleport_near(m, cx, to);
}

/// The same with a place; whether it found a spot.
pub fn teleport_near(m: &mut Mob, cx: &mut Cx, to: [f64; 3]) -> bool {
    if teleport::held(m, cx) {
        return false;
    }
    let t = to.map(|v| v.floor() as i32);
    let (from, mark) = (m.pos, cx.out.len());
    for _ in 0..10 {
        let xd = m.rng.range(-3, 3);
        let zd = m.rng.range(-3, 3);
        if xd.abs() >= 2 || zd.abs() >= 2 {
            let yd = m.rng.range(-1, 1);
            if maybe_teleport(m, cx, [t[0] + xd, t[1] + yd, t[2] + zd]) {
                teleport::ask(m, cx, from, None, mark);
                return true;
            }
        }
    }
    false
}

fn maybe_teleport(m: &mut Mob, cx: &mut Cx, p: [i32; 3]) -> bool {
    if !can_teleport_to(m, cx, p) {
        return false;
    }
    let to = [p[0] as f64 + 0.5, p[1] as f64 + cx.ways().lift(p, m.width()), p[2] as f64 + 0.5];
    m.pos = to;
    m.old_pos = to;
    nav_of(m).stop();
    true
}

fn can_teleport_to(m: &Mob, cx: &Cx, p: [i32; 3]) -> bool {
    if m.ai.nav.path_type(m, cx, p) != PathType::Walkable {
        return false;
    }
    let below = cx.view.block(p[0], p[1] - 1, p[2]);
    if !m.b.can_fly_to_owner(m) && crate::data::blocks::registry().block_of(below).name.ends_with("_leaves") {
        return false;
    }
    let here = m.block_pos();
    // (Somewhat higher on a moving structure, whose floors are seldom level with the world's blocks.)
    let lift = cx.ways().lift(p, m.width());
    let b = m.bb();
    let up = if lift > 0.0 { p[1] as f64 + lift - b.min[1] } else { (p[1] - here[1]) as f64 };
    let d = [(p[0] - here[0]) as f64, up, (p[2] - here[2]) as f64];
    let moved = crate::game::physics::Aabb { min: [b.min[0] + d[0], b.min[1] + d[1], b.min[2] + d[2]], max: [b.max[0] + d[0], b.max[1] + d[1], b.max[2] + d[2]] };
    motion::no_collision(m, cx, &moved)
}

/// `TamableAnimal.feed`: use one of the item and heal by its nutrition times a factor.
pub fn feed(m: &mut Mob, cx: &mut Cx, player: &Ent, item: &ItemStack, factor: f32, default_heal: f32) -> Interact {
    let left = use_item(item, player);
    let heal = item.food().map_or(default_heal, |f| factor * f.nutrition as f32);
    heal_naturally(m, heal);
    let b = m.b;
    b.eating_sound(m, cx);
    Interact::Consume(left)
}

/// `LivingEntity.healNaturally`.
pub fn heal_naturally(m: &mut Mob, heal: f32) {
    if heal > 0.0 && can_heal_naturally(m) {
        let h = (m.health + heal).min(m.max_health());
        m.set_health(h);
    }
}

/// `LivingEntity.canHealNaturally`.
pub fn can_heal_naturally(m: &Mob) -> bool {
    m.health > 0.0 && m.health < m.max_health()
}

/// Entity event 7 (hearts, tamed) or 6 (smoke, not this time).
pub fn taming_event(m: &Mob, cx: &mut Cx, success: bool) {
    cx.push(Action::EntityEvent { id: m.id, event: if success { 7 } else { 6 } });
}

// ----- NeutralMob -----

/// `isAngry`.
pub fn is_angry(m: &Mob, cx: &Cx) -> bool {
    m.anger_end > 0 && m.anger_end - cx.tick as i64 > 0
}

/// `startPersistentAngerTimer` with the type's anger time (ticks, inclusive range).
pub fn start_anger_timer(m: &mut Mob, cx: &Cx) {
    let (lo, hi) = m.b.anger_time(m);
    let t = lo + m.rng.int(hi - lo + 1);
    m.anger_end = cx.tick as i64 + t as i64;
}

/// `stopBeingAngry`.
pub fn stop_being_angry(m: &mut Mob) {
    m.last_hurt_by_mob = None;
    if let Some(r) = m.rare_mut() {
        (r.last_hurt_by_uuid, r.angry_at) = (None, None);
    }
    m.set_target(None);
    m.anger_end = -1;
}

/// `forgetCurrentTargetAndRefreshUniversalAnger`.
pub fn forget_target_and_refresh_anger(m: &mut Mob, cx: &mut Cx) {
    stop_being_angry(m);
    start_anger_timer(m, cx);
}

/// `isValidPlayerTarget`: a player in survival or adventure, not on peaceful.
fn valid_player_target(t: &Ent, cx: &Cx) -> bool {
    t.player && !t.has(Ent::CREATIVE) && !t.has(Ent::SPECTATOR) && cx.difficulty != Difficulty::Peaceful
}

/// `isAngryAtAllPlayers`.
pub fn angry_at_all_players(m: &Mob, cx: &Cx) -> bool {
    cx.universal_anger && is_angry(m, cx) && m.angry_at.is_none()
}

/// `isAngryAt`.
pub fn is_angry_at(m: &Mob, cx: &Cx, t: &Ent) -> bool {
    if !crate::game::mob::goals::can_attack(m, cx, t) {
        return false;
    }
    if valid_player_target(t, cx) && angry_at_all_players(m, cx) {
        return true;
    }
    m.angry_at == Some(t.uuid)
}

/// `updatePersistentAnger`, from `aiStep`.
pub fn update_anger(m: &mut Mob, cx: &mut Cx, stay_angry_if_target_present: bool) {
    let prev = m.target.or(m.unfit_target).and_then(|id| cx.scene.get(id)).cloned();
    if let Some(p) = &prev {
        if !p.alive() && m.angry_at == Some(p.uuid) && !p.player {
            stop_being_angry(m);
            return;
        }
    }
    let target = prev.filter(|t| crate::game::mob::goals::can_attack(m, cx, t));
    if let Some(t) = &target {
        let new = m.angry_at != Some(t.uuid);
        if new {
            m.angry_at = Some(t.uuid);
        }
        if new || stay_angry_if_target_present {
            start_anger_timer(m, cx);
        }
    }
    if m.angry_at.is_some() && !is_angry(m, cx) && (target.as_ref().is_none_or(|t| !valid_player_target(t, cx)) || !stay_angry_if_target_present) {
        stop_being_angry(m);
    }
    if let Some(u) = m.angry_at {
        if let Some(p) = cx.scene.player_by_uuid(u) {
            if p.has(Ent::CREATIVE) || p.has(Ent::SPECTATOR) || cx.difficulty == Difficulty::Peaceful {
                stop_being_angry(m);
            }
        }
    }
}

/// `NeutralMob.playerDied`: with forgive_dead_players, a dead player is forgiven.
pub fn player_died(m: &mut Mob, player: Uuid, forgive: bool) {
    if forgive && m.angry_at == Some(player) {
        stop_being_angry(m);
    }
}

