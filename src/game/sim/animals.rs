//! What land animals do to the world beyond their own tick.

use super::gameevent::GameCtx;
use super::*;
use crate::game::gameevent::GameEvent;
use crate::game::physics::Aabb;

impl Sim {
    /// `ShearsDispenseItemBehavior.tryShearEntity` past the leads: shears the first mob in
    /// front of the dispenser that has something to shear off.
    pub(super) fn dispenser_shears(&mut self, block: [i32; 3], shears: &ItemStack) -> bool {
        let min = block.map(|a| a as f64);
        let area = Aabb { min, max: min.map(|a| a + 1.0) };
        let mut there: Vec<i32> = self.mobs.list.values().filter(|m| !m.removed && m.bb().intersects(&area)).map(|m| m.id).collect();
        there.sort_unstable();
        there.into_iter().any(|id| {
            self.with_mob(id, |m, cx| {
                let b = m.b;
                b.shear(m, cx, 4, shears)
            })
            .unwrap_or(false)
        })
    }

    /// `BrushArmadilloDispenseBehavior`: brushes the first grown armadillo in front of the
    /// dispenser.
    pub(super) fn dispenser_brushes(&mut self, block: [i32; 3], brush: &ItemStack) -> bool {
        let min = block.map(|a| a as f64);
        let area = Aabb { min, max: min.map(|a| a + 1.0) };
        let is_one = |m: &&Box<mob::Mob>| m.ty == mob::types_gen::id::ARMADILLO && !m.removed && m.alive() && m.bb().intersects(&area);
        let mut there: Vec<i32> = self.mobs.list.values().filter(is_one).map(|m| m.id).collect();
        there.sort_unstable();
        there.into_iter().any(|id| self.with_mob(id, |m, cx| mob::kinds::armadillo::brush(m, cx, brush, None)).unwrap_or(false))
    }

    /// `CaveVines.use` by a fox: the berries pop off the vine at `pos`.
    pub(super) fn pick_glow_berries(&mut self, pos: [i32; 3], by: i32) {
        let state = self.world.get_block(pos[0], pos[1], pos[2]);
        if registry().block_of(state).name.starts_with("cave_vines") && self.plant_use(pos, state, &ItemStack::EMPTY, Some(by)) {
            let new = self.world.get_block(pos[0], pos[1], pos[2]);
            self.game_event_at(GameEvent::BlockChange, pos, GameCtx { source: Some(by), state: Some(new) });
        }
    }
}
