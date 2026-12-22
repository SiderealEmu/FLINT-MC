//! Mobs, boats, carts and projectiles in portals: vanilla's `Entity.setAsInsidePortal`,
//! `canUsePortal`, `getDimensionChangingDelay` and `handlePortal`. The trip itself moves an
//! entity between levels, so the simulation makes it (`sim/travel.rs`).

use super::blocks::{self, Special};
use super::types_gen::{base, id, meta};
use super::{Action, Cx, Mob, MobType};
use crate::game::physics::Aabb;
use crate::game::player::PortalKind;

/// What an entity remembers of portals (`portalProcess`, `portalCooldown`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Portal {
    /// The portal it stands in and the block it entered by, used at its next tick.
    pub inside: Option<(PortalKind, [i32; 3])>,
    /// Ticks before portals work again after a trip; standing in a portal keeps it up.
    pub cooldown: i32,
}

/// `Entity.canUsePortal(ignorePassenger)`.
pub fn can_use(m: &Mob, ignore_passenger: bool) -> bool {
    if m.t.is_a(base::THROWABLEPROJECTILE) {
        // `ThrowableProjectile.canUsePortal`: always.
        return true;
    }
    if matches!(m.ty, id::ENDER_DRAGON | id::WITHER | id::FISHING_BOBBER) {
        return false;
    }
    if m.ty == id::CREAKING && matches!(m.data.get(meta::CREAKING_HOME_POS), super::data::Value::Pos(Some(_))) {
        return false;
    }
    (ignore_passenger || m.vehicle.is_none()) && m.alive() && !m.removed && !(m.t.has(MobType::LIVING) && super::sleep::sleeping(m))
}

/// `Entity.getDimensionChangingDelay`: 300 ticks, 10 for vehicles and for whatever a player
/// steers, 2 for projectiles.
pub fn delay(m: &Mob, player_first: bool) -> i32 {
    if m.t.is_a(base::PROJECTILE) {
        2
    } else if player_first || m.t.is_a(base::VEHICLEENTITY) {
        10
    } else {
        300
    }
}

/// Whether the first passenger is a player.
fn player_first(m: &Mob, cx: &Cx) -> bool {
    m.passengers.first().is_some_and(|&p| cx.scene.get(p).is_some_and(|e| e.player))
}

/// `Entity.setAsInsidePortal`: the first portal block met in a tick counts, a portal of
/// another kind takes over.
pub fn enter(m: &mut Mob, kind: PortalKind, pos: [i32; 3], player_first: bool) {
    if m.portal.cooldown > 0 {
        m.portal.cooldown = delay(m, player_first);
    } else if m.portal.inside.is_none_or(|(k, _)| k != kind) {
        m.portal.inside = Some((kind, pos));
    }
}

/// The blocks a mob stands in hold a nether or an end portal. (Gateways have a cooldown of
/// their own, which the simulation keeps: `Action::Gateway`.)
pub fn touch(m: &mut Mob, cx: &Cx, kind: PortalKind, pos: [i32; 3]) {
    if can_use(m, false) {
        let first = player_first(m, cx);
        enter(m, kind, pos, first);
    }
}

/// `Entity.handlePortal`, at the start of a tick: the cooldown runs, and an entity that
/// stood in a portal goes through (nobody but players waits in nether portals). True when it
/// goes: the simulation takes over from here.
pub fn handle(m: &mut Mob, cx: &mut Cx) -> bool {
    if m.portal.cooldown > 0 {
        m.portal.cooldown -= 1;
    }
    let Some((kind, pos)) = m.portal.inside.take() else { return false };
    if !can_use(m, false) {
        return false;
    }
    m.portal.cooldown = delay(m, player_first(m, cx));
    cx.push(Action::UsePortal { id: m.id, kind, pos });
    true
}

/// Which portal a block is, if any.
pub fn kind_of(sp: Special) -> Option<PortalKind> {
    match sp {
        Special::NetherPortal => Some(PortalKind::Nether),
        Special::EndPortal => Some(PortalKind::End),
        Special::EndGateway => Some(PortalKind::Gateway),
        _ => None,
    }
}

