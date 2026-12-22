//! Scaffolding, ported from vanilla 26.4.1 `ScaffoldingBlock`: each piece keeps its distance
//! from support (0 on a sturdy block, +1 per step sideways), pieces 7 away fall as falling
//! blocks, and pieces that lose support break.

use super::update::*;
use super::*;

pub(super) fn is_scaffolding(state: u16) -> bool {
    registry().block_of(state).name == "scaffolding"
}

fn distance_of(state: u16) -> u8 {
    registry().prop(state, "distance").and_then(|v| v.parse().ok()).unwrap_or(7)
}

impl Sim {
    /// The state scaffolding at `p` should have now (distance, bottom), keeping its water.
    fn scaffolding_now(&self, state: u16, p: P) -> u16 {
        let water = registry().prop(state, "waterlogged") == Some("true");
        place::scaffolding_state(&|x, y, z| self.bs([x, y, z]), state, p[0], p[1], p[2], water)
    }

    /// `ScaffoldingBlock.onPlace`: check again next tick.
    pub(super) fn scaffolding_on_place(&mut self, state: u16, p: P) {
        if is_scaffolding(state) {
            self.schedule_block(p, kind::block(state), 1, 0);
        }
    }

    /// `ScaffoldingBlock.updateShape`: check again next tick (water inside flows on its own).
    pub(super) fn scaffolding_update_shape(&mut self, state: u16, p: P) {
        if is_scaffolding(state) {
            self.schedule_block(p, kind::block(state), 1, 0);
        }
    }

    /// `ScaffoldingBlock.tick`: take the new distance; at 7 a piece that already was 7 falls,
    /// one that just lost its support breaks.
    pub(super) fn scaffolding_tick(&mut self, state: u16, p: P) -> bool {
        if !is_scaffolding(state) {
            return false;
        }
        let new = self.scaffolding_now(state, p);
        if distance_of(new) == 7 {
            if distance_of(state) == 7 {
                self.start_falling(p, new, None);
            } else {
                self.destroy_block_world(p, true, 512);
            }
        } else if new != state {
            self.set_and_update(p, new);
        }
        true
    }

    /// `ScaffoldingBlock.canSurvive`.
    pub(super) fn scaffolding_can_survive(&self, p: P) -> bool {
        place::scaffolding_distance(&|x, y, z| self.world.support(x, y, z), p[0], p[1], p[2]) < 7
    }
}
