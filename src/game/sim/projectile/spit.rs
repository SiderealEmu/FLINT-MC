//! Llama spit, ported from vanilla 26.4.1 `LlamaSpit`.
//!
//! A llama spits with `projectile::llama_spit` and `projectile::spit_at` (the mobs side).
//! Here it flies: it hits what is ahead first, then is gone if it is buried in blocks or in
//! water, else it slows down, falls and moves. An entity it hits takes 1 point of spit damage
//! from the llama and the spit flies on; a block ends it.

use super::*;

/// `LlamaSpit.getDefaultGravity`.
const GRAVITY: f64 = 0.06;
/// `LlamaSpit.getAirDrag`.
const DRAG: f64 = 0.99_f32 as f64;

impl Sim {
    /// `LlamaSpit.tick`.
    pub(super) fn spit_tick(&mut self, m: &mut Mob) {
        let owner = self.owner_of(m);
        self.projectile_tick_tail(m, owner);
        if m.removed {
            return;
        }
        let movement = m.vel;
        if let Some(hit) = self.hit_on_move_vector(m, owner) {
            self.hit_target_or_deflect(m, owner, hit);
        }
        let to = add(m.pos, movement);
        update_rotation(m);
        // Gone once no block it touches is air, or in water.
        if !self.any_air_in(&m.bb()) || pj::proj(m).is_some_and(|p| p.in_water) {
            m.removed = true;
            return;
        }
        m.vel = movement.map(|v| v * DRAG);
        if !m.no_gravity {
            m.vel[1] -= GRAVITY;
        }
        m.pos = to;
    }

    /// Whether any block a box touches is air (`Level.getBlockStates(box)`, whole blocks
    /// from the floor of each corner).
    fn any_air_in(&self, bb: &Aabb) -> bool {
        let (x0, y0, z0) = (bb.min[0].floor() as i32, bb.min[1].floor() as i32, bb.min[2].floor() as i32);
        let (x1, y1, z1) = (bb.max[0].floor() as i32, bb.max[1].floor() as i32, bb.max[2].floor() as i32);
        for x in x0..=x1 {
            for y in y0..=y1 {
                for z in z0..=z1 {
                    if crate::data::behavior::air(self.world.get_block(x, y, z)) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// `LlamaSpit.onHitEntity` / `onHitBlock`: 1 spit damage from a living owner (the spit
    /// flies on), or gone at a block.
    pub(super) fn spit_hit(&mut self, m: &mut Mob, owner: Option<Owner>, hit: Hit) {
        match hit {
            Hit::Entity(t, _) => {
                if let Some(o) = owner.filter(|o| self.is_living(o.id, o.player)) {
                    self.projectile_hurt(m, Some(o), t, DamageKind::Spit, 1.0, [0.0; 3]);
                }
            }
            Hit::Block(_) => m.removed = true,
        }
    }
}
