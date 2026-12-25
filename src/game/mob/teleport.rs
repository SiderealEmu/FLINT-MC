//! `LivingEntity.randomTeleport`: drop from a point onto a block entities may teleport to,
//! if the mob fits there without touching liquid (endermen, cats' morning gifts...).

use super::kinds::animal::BlockTag;
use super::goals::nav_of;
use super::{Action, Cx, Mob, view};
use crate::data::blocks::{flag, registry};
use crate::game::collide::Who;

/// A mob that teleported while a plugin listens for that: where it was, and all that comes of it.
#[derive(Debug)]
pub struct Gone {
    pub id: i32,
    pub from: [f64; 3],
    /// The face a shulker held on to there.
    pub face: Option<u8>,
    pub then: Vec<Action>,
}

/// Whether a plugin had it stay a moment ago.
pub fn held(m: &Mob, cx: &Cx) -> bool {
    cx.ask_teleports && cx.tick < m.no_jumps_until
}

/// It teleported from there, and what it did since `mark` (the length of `cx.out` before) came of
/// that: a plugin that listens is asked, and until then nobody hears of it.
pub fn ask(m: &Mob, cx: &mut Cx, from: [f64; 3], face: Option<u8>, mark: usize) {
    if cx.ask_teleports {
        let then = cx.out.split_off(mark);
        cx.push(Action::Teleported(Box::new(Gone { id: m.id, from, face, then })));
    }
}

static ENTITIES_CAN_TELEPORT_TO: BlockTag = BlockTag::new("entities_can_teleport_to");

/// Teleport to (x, y, z), dropping down to the first block in `entities_can_teleport_to`.
/// `invalid` rejects the landing block or any block the mob would stand in. Plays entity
/// event 46 (portal particles) when `particles`. True if the mob moved.
pub fn random_teleport(m: &mut Mob, cx: &mut Cx, x: f64, y: f64, z: f64, particles: bool, invalid: impl Fn(u16) -> bool) -> bool {
    let (x, z) = cx.view.border().clamp(x, z);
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
            if view::has_collision_for(cx.view, &Who { feet: y, at: Some([x, z]), ..Who::mob(m) }, &bb) {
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
