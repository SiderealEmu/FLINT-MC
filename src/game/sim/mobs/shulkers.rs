//! What a shulker's shell does to others, applied by the sim after the mob pass (the
//! shulker itself is in `mob::kinds::shulker`).

use crate::game::mob::types_gen::id as ty;
use crate::game::physics::Aabb;
use crate::game::sim::Sim;

impl Sim {
    /// `Shulker.onPeekAmountChange`: the opening shell of shulker `by` sweeps `area` and
    /// moves whatever is in it by `step`. Players are not included: clients move their own
    /// player, as with pistons.
    pub(crate) fn push_by_lid(&mut self, by: i32, area: &Aabb, step: [f64; 3]) {
        let stack = self.root_vehicle(by);
        for (id, _) in self.entities_in_box(area) {
            let shell = self.mobs.list.get(&id).is_some_and(|m| m.ty == ty::SHULKER || m.no_physics);
            if id == by || shell || self.root_vehicle(id) == stack || self.knock_off_hanging(id) {
                continue;
            }
            self.nudge_entity(id, step);
        }
    }
}
