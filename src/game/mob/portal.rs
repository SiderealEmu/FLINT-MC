//! Mobs, boats, carts and projectiles in portals: vanilla's `Entity.setAsInsidePortal`,
//! `canUsePortal`, `getDimensionChangingDelay` and `handlePortal`. The trip itself moves an
//! entity between levels, so the simulation makes it (`sim/travel.rs`).

use super::blocks::{self, Special};
use super::motion::swept_hits;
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

/// The portal blocks a box `w` wide and `h` high meets on its way from `from` to `to`
/// (`Entity.checkInsideBlocks`; end portals only fill the middle of their block), for what
/// does not feel the other blocks it passes.
pub fn along(block: &dyn Fn(i32, i32, i32) -> u16, from: [f64; 3], to: [f64; 3], w: f64, h: f64, met: &mut dyn FnMut(PortalKind, [i32; 3])) {
    let e = 1.0e-5_f32 as f64;
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let at_from = Aabb::at(from, w, h);
    let small = at_from.inflate(-e, -e, -e);
    let lo: [i32; 3] = std::array::from_fn(|a| (small.min[a] + d[a].min(0.0)).floor() as i32);
    let hi: [i32; 3] = std::array::from_fn(|a| (small.max[a] + d[a].max(0.0)).floor() as i32);
    for x in lo[0]..=hi[0] {
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                let Some(kind) = kind_of(blocks::special(block(x, y, z))) else { continue };
                let (y0, y1) = if kind == PortalKind::End { (6.0 / 16.0, 12.0 / 16.0) } else { (0.0, 1.0) };
                let shape = Aabb { min: [x as f64, y as f64 + y0, z as f64], max: [x as f64 + 1.0, y as f64 + y1, z as f64 + 1.0] };
                if swept_hits(if kind == PortalKind::End { &at_from } else { &small }, d, &shape) {
                    met(kind, [x, y, z]);
                }
            }
        }
    }
}
