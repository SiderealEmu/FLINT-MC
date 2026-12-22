//! What a shulker's shell does to others, applied by the sim after the mob pass (the
//! shulker itself is in `mob::kinds::shulker`), and the lid of an opening shulker box, which
//! pushes the same way.

use crate::game::mob::types_gen::id as ty;
use crate::game::mob::view::{Region, has_collision};
use crate::game::physics::Aabb;
use crate::data::blocks::registry;
use crate::game::kind;
use crate::game::mob::kinds::shulker::{STEP, shell};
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

    /// `ShulkerBoxBlock.canOpen` turned round: something is in the half block in front of the
    /// lid of a closed box, a block or an entity others can't move through.
    pub(crate) fn lid_blocked(&self, pos: [i32; 3], state: u16) -> bool {
        let dir = kind::get_dir(state, "facing").unwrap_or(1);
        let area = shell(1.0, dir, 0.0, 0.5, [pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5]).inflate(-1.0e-6, -1.0e-6, -1.0e-6);
        has_collision(&Region::new(&self.world), &area) || self.mobs.list.values().any(|m| m.solid && !m.removed && m.bb().intersects(&area))
    }

    /// A shulker box opens (its first viewer) or closes (the last one left).
    pub(crate) fn shulker_box_lid(&mut self, pos: [i32; 3], open: bool) {
        self.eng.box_lids.entry(pos).or_insert((0, open)).1 = open;
    }

    /// `ShulkerBoxBlockEntity.updateAnimation`: a tenth of the way each tick, and on its way
    /// open the lid moves what is in front of it.
    pub(crate) fn tick_box_lids(&mut self) {
        if self.eng.box_lids.is_empty() {
            return;
        }
        for pos in self.eng.box_lids.keys().copied().collect::<Vec<_>>() {
            let state = self.bs(pos);
            let lid = self.eng.box_lids.get_mut(&pos).unwrap();
            let gone = !registry().block_of(state).name.ends_with("shulker_box");
            if gone || (!lid.1 && lid.0 <= 1) {
                self.eng.box_lids.remove(&pos);
                self.stand_lids();
                if !gone {
                    self.lid_moved(pos);
                }
                continue;
            }
            if !lid.1 {
                lid.0 -= 1;
                let begins = lid.0 == 9;
                self.stand_lids();
                if begins {
                    self.lid_moved(pos);
                }
            } else if lid.0 < 10 {
                let from = lid.0 as f32 / 10.0;
                lid.0 += 1;
                let turns = matches!(lid.0, 1 | 10);
                let dir = kind::get_dir(state, "facing").unwrap_or(1);
                let area = shell(1.0, dir, from, from + 0.1, [pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5]);
                self.stand_lids();
                if turns {
                    self.lid_moved(pos);
                }
                self.push_by_lid(-1, &area, STEP[dir as usize].map(|c| c as f64 * (0.1 + 0.01)));
            }
        }
    }

    /// The boxes everything else meets of open shulker boxes (`ShulkerBoxBlockEntity.
    /// getBoundingBox`): half a block longer when all the way open.
    fn stand_lids(&self) {
        let boxes = self.eng.box_lids.iter().map(|(&pos, lid)| {
            let dir = kind::get_dir(self.bs(pos), "facing").unwrap_or(1);
            let b = shell(1.0, dir, -1.0, lid.0 as f32 * 0.05, [pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5]);
            [b.min, b.max]
        });
        // Only its back holds anything: a ladder's, or a slab's below or above.
        let open = self.eng.box_lids.keys().map(|&pos| {
            let r = registry();
            let dir = kind::get_dir(self.bs(pos), "facing").unwrap_or(1);
            let back = match dir {
                0 => r.state("smooth_stone_slab", |k| (k == "type").then_some("top")),
                1 => r.state("smooth_stone_slab", |_| None),
                d => r.state("ladder", |k| (k == "facing").then_some(kind::DIR_NAMES[d as usize])),
            }
            .unwrap();
            (pos, back)
        });
        self.world.lids.set(boxes.collect(), open.collect());
    }

    /// `ShulkerBoxBlockEntity.doNeighborUpdates`, as it begins to open, stands open, begins
    /// to close and is shut: what hangs on its sides falls off, power stops or flows again.
    fn lid_moved(&mut self, pos: [i32; 3]) {
        let state = self.sup(pos);
        self.update_neighbour_shapes(state, pos, 3, 512);
        self.update_neighbors_at(pos, kind::block(self.bs(pos)));
    }
}
