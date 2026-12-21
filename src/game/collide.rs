//! Block collision shapes that depend on who runs into the block (vanilla
//! `EntityCollisionContext`). Scaffolding carries what stands on top of it and lets everything
//! else through; powder snow carries light mobs, leather boots and falling blocks, and catches
//! what falls far. Every other block has one shape for all, read straight from the registry.

use super::inventory;
use super::mob::{Mob, motion};
use super::player::Player;
use crate::data::blocks::{flag, registry};

/// How an entity takes powder snow.
#[derive(Clone, Copy)]
pub enum Snow<'a> {
    /// It sinks in.
    Sinks,
    /// It walks on top: the `powder_snow_walkable_mobs` tag or leather boots. Asked of the
    /// mob only when there is snow.
    Mob(&'a Mob),
    /// It walks on top (a player in leather boots).
    Boots,
    /// Falling blocks come to rest on it.
    Rests,
}

/// Who runs into the blocks.
#[derive(Clone, Copy)]
pub struct Who<'a> {
    /// Its feet (`entityBottom`).
    pub feet: f64,
    /// Sneaking (`isDescending`): down through scaffolding and snow.
    pub descending: bool,
    /// How far it has fallen: more than 2.5 blocks and powder snow stops it.
    pub fallen: f64,
    pub snow: Snow<'a>,
}

impl<'a> Who<'a> {
    /// Nobody (`CollisionContext.empty`): scaffolding is solid, powder snow is not.
    pub const NONE: Who<'static> = Who { feet: f64::INFINITY, descending: false, fallen: 0.0, snow: Snow::Sinks };

    /// A thing that is not alive, with its feet here.
    pub fn thing(feet: f64) -> Who<'static> {
        Who { feet, ..Who::NONE }
    }

    pub fn mob(m: &'a Mob) -> Who<'a> {
        Who { feet: m.pos[1], descending: m.crouching, fallen: m.fall_distance, snow: Snow::Mob(m) }
    }

    pub fn player(p: &Player) -> Who<'static> {
        let boots = p.inv.slots[inventory::FEET].info().name == "leather_boots";
        Who { feet: p.snap.pos.y, descending: p.env.sneaking, fallen: p.fall_distance, snow: if boots { Snow::Boots } else { Snow::Sinks } }
    }

    /// `CollisionContext.isAbove` for a shape whose top is at `top`.
    fn above(&self, top: f64) -> bool {
        self.feet > top - 1.0e-5_f32 as f64
    }
}

/// The collision boxes `who` meets of a block in state `state` at height `y`.
#[inline]
pub fn boxes(state: u16, y: i32, who: &Who) -> &'static [[f32; 6]] {
    let reg = registry();
    let info = reg.info(state);
    if info.has(flag::SHAPE_BY_ENTITY) { by_entity(state, y, who) } else { &reg.shapes[info.shape as usize] }
}

#[cold]
fn by_entity(state: u16, y: i32, who: &Who) -> &'static [[f32; 6]] {
    let reg = registry();
    let top = y as f64 + 1.0;
    if reg.block_of(state).name == "scaffolding" {
        // `ScaffoldingBlock.getCollisionShape`.
        if who.above(top) && !who.descending {
            return &reg.shapes[reg.info(state).shape as usize];
        }
        let hangs = reg.prop(state, "distance") != Some("0") && reg.prop(state, "bottom") == Some("true");
        return if hangs && who.above(y as f64) { &[[0.0, 0.0, 0.0, 1.0, 0.125, 1.0]] } else { &[] };
    }
    // `PowderSnowBlock.getCollisionShape`.
    if who.fallen > 2.5 {
        return &[[0.0, 0.0, 0.0, 1.0, 0.9, 1.0]];
    }
    let carries = match who.snow {
        Snow::Sinks => false,
        Snow::Rests => return &[[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]],
        Snow::Boots => true,
        Snow::Mob(m) => motion::can_walk_on_powder_snow(m),
    };
    if carries && who.above(top) && !who.descending { &[[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]] } else { &[] }
}
