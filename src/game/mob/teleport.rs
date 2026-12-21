//! `LivingEntity.randomTeleport`: drop from a point onto a block entities may teleport to,
//! if the mob fits there without touching liquid (endermen, cats' morning gifts...).

use super::kinds::animal::BlockTag;
use super::goals::nav_of;
use super::{Action, Cx, Mob, view};
use crate::data::blocks::{flag, registry};
use crate::game::collide::Who;

static ENTITIES_CAN_TELEPORT_TO: BlockTag = BlockTag::new("entities_can_teleport_to");

/// Teleport to (x, y, z), dropping down to the first block in `entities_can_teleport_to`.
/// `invalid` rejects the landing block or any block the mob would stand in. Plays entity
/// event 46 (portal particles) when `particles`. True if the mob moved.
pub fn random_teleport(m: &mut Mob, cx: &mut Cx, x: f64, y: f64, z: f64, particles: bool, invalid: impl Fn(u16) -> bool) -> bool {
    const BORDER: f64 = 29_999_984.0;
    let (x, z) = (x.clamp(-BORDER, BORDER), z.clamp(-BORDER, BORDER));
    let mut p = [x.floor() as i32, y.floor() as i32, z.floor() as i32];
    if !cx.view.loaded(p[0], p[2]) {
        return false;
    }
    let mut y = y;
    let r = registry();
    while p[1] > cx.dim.min_y {
        p[1] -= 1;
        let state = cx.view.block(p[0], p[1], p[2]);
        if ENTITIES_CAN_TELEPORT_TO.has(r.block_index(state)) {
            if invalid(state) {
                return false;
            }
            let to = [x, y, z];
            let bb = m.bb_at(to);
            if view::has_collision_for(cx.view, &Who { feet: y, ..Who::mob(m) }, &bb) {
                return false;
            }
            let (lo, hi) = (
                [bb.min[0].floor() as i32, bb.min[1].floor() as i32, bb.min[2].floor() as i32],
                [bb.max[0].ceil() as i32, bb.max[1].ceil() as i32, bb.max[2].ceil() as i32],
            );
            for bx in lo[0]..hi[0] {
                for by in lo[1]..hi[1] {
                    for bz in lo[2]..hi[2] {
                        let s = cx.view.block(bx, by, bz);
                        if r.info(s).has(flag::HAS_FLUID) || invalid(s) {
                            return false;
                        }
                    }
                }
            }
            if !m.b.can_randomly_teleport_to(m, cx, to) {
                return false;
            }
            m.pos = to;
            m.old_pos = to;
            m.tracker.force = true;
            if particles {
                cx.push(Action::EntityEvent { id: m.id, event: 46 });
            }
            nav_of(m).stop();
            return true;
        }
        y -= 1.0;
    }
    false
}
