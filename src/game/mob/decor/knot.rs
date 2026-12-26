//! The knot a lead makes on a fence (vanilla `LeashFenceKnotEntity`).
//!
//! A knot is a block-attached entity like a frame: it belongs to one fence block, does no
//! physics, and its tick only counts to the next look at its fence. It holds nothing
//! itself: the leashed entities remember it (`Leash::Tied`), and the simulation removes a
//! knot once nothing is tied to it (`sim/leash.rs`). Knots are never saved; a leashed
//! entity that loads makes its knot again.

use super::super::kinds::{Behavior, Interact, Kind};
use super::super::scene::Ent;
use super::super::{Cx, Damage, Mob, leash};
use super::{Hang, attached_hurt, hang, hang_mut};
use crate::game::ItemStack;

/// `LeashFenceKnotEntity.survives`: its block is still a fence.
pub fn survives(m: &Mob, cx: &Cx) -> bool {
    let Some(h) = hang(m) else { return true };
    is_fence(cx.view.block(h.pos[0], h.pos[1], h.pos[2]))
}

/// `BlockTags.FENCES`.
pub fn is_fence(state: u16) -> bool {
    let b = crate::data::blocks::registry().block_index(state);
    crate::data::items::tags().block("fences").is_some_and(|t| t.contains(b))
}

/// Where Bedrock has the knot of a fence block: around the middle of its lower half.
pub fn bedrock_pos(fence: [i32; 3]) -> [f64; 3] {
    [fence[0] as f64 + 0.5, fence[1] as f64 + 0.25, fence[2] as f64 + 0.5]
}

pub struct Knot;
pub static KNOT: Knot = Knot;

impl Behavior for Knot {
    fn create(&self, m: &mut Mob) {
        let p = [m.pos[0].floor() as i32, m.pos[1].floor() as i32, m.pos[2].floor() as i32];
        m.kind = Kind::Hanging(Hang { pos: p, since_check: 0, drop_chance: 1.0, fixed: false, indexed: None });
        m.solid = false;
        m.pos = leash::knot_pos(p);
        m.old_pos = m.pos;
    }

    fn pushable(&self, _m: &Mob) -> bool {
        false
    }

    /// `BlockAttachedEntity.tick`: every 101st tick it looks whether its fence is still
    /// there; without it the knot goes, with the sound of a lead coming off.
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        if m.pos[1] < (cx.dim.min_y - 64) as f64 {
            m.removed = true;
            return;
        }
        let Some(h) = hang_mut(m) else { return };
        let t = h.since_check;
        h.since_check += 1;
        if t >= super::LOOKS_EVERY {
            h.since_check = 0;
            if !survives(m, cx) {
                super::fall(m, cx);
            }
        }
    }

    /// `BlockAttachedEntity.thunderHit`: lightning does nothing to it.
    fn thunder_hit(&self, _m: &mut Mob, _cx: &mut Cx, _bolt: i32) -> bool {
        true
    }

    /// Any hit takes the knot off; what was tied to it drops its lead on its next tick.
    fn hurt_non_living(&self, m: &mut Mob, cx: &mut Cx, d: Damage, _amount: f32) -> bool {
        attached_hurt(m, cx, &d)
    }

    fn kill(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        super::kill(m, cx);
        true
    }

    /// Clicks on a knot are the simulation's (they move leads between the knot and the
    /// player's hand).
    fn interact(&self, _m: &mut Mob, _cx: &mut Cx, _player: &Ent, _hand: u8, _held: &ItemStack) -> Interact {
        Interact::Pass
    }
}
