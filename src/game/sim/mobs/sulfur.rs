//! What sulfur cubes (`mob::kinds::sulfur_cube`) need from the world around them: redstone
//! that lights their fuse, and dispensers that feed, light and shear them.

use crate::game::item::ItemStack;
use crate::game::mob::kinds::sulfur_cube as cube;
use crate::game::mob::types_gen::id as ty;
use crate::game::mob::{Cx, Mob};
use crate::game::physics::Aabb;
use crate::game::sim::Sim;

impl Sim {
    /// `SulfurCube.primeWhenOnPoweredPosition`.
    pub(super) fn prime_cube_if_powered(&mut self, id: i32) {
        let Some(p) = self.mobs.list.get(&id).filter(|m| cube::can_explode(m)).map(|m| m.block_pos()) else { return };
        // `getBestOwnOrNeighbourSignal`.
        let own = self.own_signal(self.world.get_block(p[0], p[1], p[2]), p);
        if own > 0 || self.best_neighbor_signal(p) > 0 {
            self.with_mob(id, |m, cx| cube::prime(m, cx, false));
        }
    }

    /// The first sulfur cube in a block that `f` does something with (dispensers): whether
    /// there was one.
    fn on_cube_in(&mut self, p: [i32; 3], f: impl Fn(&mut Mob, &mut Cx) -> bool) -> bool {
        let min = p.map(|c| c as f64);
        let bb = Aabb { min, max: min.map(|c| c + 1.0) };
        let ids: Vec<i32> = self.mobs.list.values().filter(|m| m.ty == ty::SULFUR_CUBE && !m.removed && m.bb().intersects(&bb)).map(|m| m.id).collect();
        ids.into_iter().any(|id| self.with_mob(id, &f) == Some(true))
    }

    /// `EquipSulfurCubeDispenseBehavior`: a cube in the block swallows one of the stack.
    pub(in crate::game::sim) fn dispense_into_cube(&mut self, p: [i32; 3], stack: &mut ItemStack) -> bool {
        let fed = cube::swallowable(stack.id) && self.on_cube_in(p, |m, cx| cube::swallow(m, cx, stack));
        if fed {
            stack.shrink(1);
        }
        fed
    }

    /// `IgniteDispenseBehavior.tryIgniteExplosiveEntities`.
    pub(in crate::game::sim) fn dispense_ignites_cube(&mut self, p: [i32; 3]) -> bool {
        self.on_cube_in(p, |m, cx| cube::prime(m, cx, false))
    }

    /// A dispenser's shears take the block out of a cube.
    pub(in crate::game::sim) fn dispense_shears_cube(&mut self, p: [i32; 3]) -> bool {
        self.on_cube_in(p, |m, cx| {
            let ready = m.alive() && cube::shearable(m);
            if ready {
                cube::shear(m, cx);
            }
            ready
        })
    }
}
