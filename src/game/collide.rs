//! Block collision shapes that depend on who runs into the block (vanilla
//! `EntityCollisionContext`). Scaffolding carries what stands on top of it and lets everything
//! else through; powder snow carries light mobs, leather boots and falling blocks, and catches
//! what falls far. Every other block has one shape for all, read straight from the registry; bamboo,
//! dripstone and sulfur spikes have it somewhere else in each column of blocks (`placed`).

use super::inventory;
use super::mob::{Mob, motion};
use super::physics::Aabb;
use super::player::Player;
use super::shape_grid::Grid;
use crate::data::blocks::{flag, registry};
use crate::data::outlines;
use crate::world::border::Edges;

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
    /// Whether there is room for it (`isPlacement`): scaffolding and powder snow never are in
    /// the way then.
    pub placing: bool,
    /// Its x and z: how near the world border it is, which is solid to whoever is inside
    /// (not to nobody in particular).
    pub at: Option<[f64; 2]>,
}

impl<'a> Who<'a> {
    /// Nobody (`CollisionContext.empty`): scaffolding is solid, powder snow is not.
    pub const NONE: Who<'static> = Who { feet: f64::INFINITY, descending: false, fallen: 0.0, snow: Snow::Sinks, placing: false, at: None };

    /// A thing that is not alive, with its feet here.
    pub fn thing(feet: f64) -> Who<'static> {
        Who { feet, ..Who::NONE }
    }

    /// A thing that is not alive, standing here.
    pub fn thing_at(pos: [f64; 3]) -> Who<'static> {
        Who { at: Some([pos[0], pos[2]]), ..Who::thing(pos[1]) }
    }

    pub fn mob(m: &'a Mob) -> Who<'a> {
        Who { feet: m.pos[1], descending: m.crouching, fallen: m.fall_distance, snow: Snow::Mob(m), placing: false, at: Some([m.pos[0], m.pos[2]]) }
    }

    pub fn player(p: &Player) -> Who<'static> {
        let boots = p.inv.slots[inventory::FEET].info().name == "leather_boots";
        Who { feet: p.snap.pos.y, descending: p.env.sneaking, fallen: p.fall_distance, snow: if boots { Snow::Boots } else { Snow::Sinks }, placing: false, at: Some([p.snap.pos.x, p.snap.pos.z]) }
    }

    /// The walls of the world border it meets on its way through `area`.
    pub fn walls(&self, border: Edges, area: &Aabb) -> impl Iterator<Item = Aabb> + use<> {
        self.at.and_then(|[x, z]| border.walls(x, z, area)).into_iter().flatten()
    }

    /// `CollisionContext.isAbove` for a shape whose top is at `top`.
    fn above(&self, top: f64) -> bool {
        self.feet > top - 1.0e-5_f32 as f64
    }
}

/// Whether rectangles `[u0, v0, u1, v1]` cover the unit square.
pub fn covers_unit_square(rects: &[[f32; 4]]) -> bool {
    if rects.is_empty() {
        return false;
    }
    let mut us: Vec<f32> = vec![0.0, 1.0];
    let mut vs: Vec<f32> = vec![0.0, 1.0];
    for r in rects {
        us.extend([r[0].clamp(0.0, 1.0), r[2].clamp(0.0, 1.0)]);
        vs.extend([r[1].clamp(0.0, 1.0), r[3].clamp(0.0, 1.0)]);
    }
    us.sort_by(f32::total_cmp);
    us.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    vs.sort_by(f32::total_cmp);
    vs.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    for i in 0..us.len() - 1 {
        for j in 0..vs.len() - 1 {
            let (cu, cv) = ((us[i] + us[i + 1]) / 2.0, (vs[j] + vs[j + 1]) / 2.0);
            if !rects.iter().any(|r| r[0] <= cu && cu <= r[2] && r[1] <= cv && cv <= r[3]) {
                return false;
            }
        }
    }
    true
}

/// The collision boxes `who` meets of a block in state `state` at height `y`.
#[inline]
pub fn boxes(state: u16, y: i32, who: &Who) -> &'static [[f32; 6]] {
    let reg = registry();
    let info = reg.info(state);
    if info.has(flag::SHAPE_BY_ENTITY) { by_entity(state, y, who) } else { &reg.shapes[info.shape as usize] }
}

/// A block's collision shape where the block is.
pub struct Placed {
    /// The boxes, seen from the block's corner (without `shift`).
    pub boxes: &'static [[f32; 6]],
    at: [f64; 3],
    /// How far the shape is moved: bamboo and dripstone do not stand in the middle.
    shift: Option<[f64; 3]>,
}

/// The collision shape `who` meets of a block in state `state` at `p`.
#[inline]
pub fn placed(state: u16, p: [i32; 3], who: &Who) -> Placed {
    let boxes = boxes(state, p[1], who);
    let shift = if !boxes.is_empty() && registry().info(state).has(flag::SHAPE_BY_PLACE) { Some(shift(state, p)) } else { None };
    Placed { boxes, at: p.map(|c| c as f64), shift }
}

/// How far the shape of a block at `p` is from the one kept in the registry.
#[cold]
fn shift(state: u16, p: [i32; 3]) -> [f64; 3] {
    let (here, kept) = (outlines::offset(state, p), outlines::offset(state, [0; 3]));
    std::array::from_fn(|a| here[a] - kept[a])
}

impl Placed {
    /// The boxes seen from the block's corner: least and greatest corner of each.
    #[inline]
    pub fn local(&self) -> impl Iterator<Item = [f64; 6]> + use<> {
        let d = self.shift.unwrap_or([0.0; 3]);
        self.boxes.iter().map(move |b| std::array::from_fn(|i| b[i] as f64 + d[i % 3]))
    }

    /// The boxes in the world.
    #[inline]
    pub fn iter(&self) -> impl Iterator<Item = Aabb> + use<> {
        let [x, y, z] = self.at;
        self.local().map(move |b| Aabb { min: [x + b[0], y + b[1], z + b[2]], max: [x + b[3], y + b[4], z + b[5]] })
    }

    pub fn is_whole(&self) -> bool {
        matches!(self.boxes, [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]])
    }

    /// What of the shape may stop something that is inside of it already (`shape_grid`).
    pub fn cells_ahead(&self, inside: &Aabb, area: &Aabb, out: &mut Vec<Aabb>) {
        if let Some(grid) = Grid::of_block(self.boxes) {
            let d = self.shift.unwrap_or([0.0; 3]);
            grid.cells_ahead(std::array::from_fn(|a| self.at[a] + d[a]), inside, area, out);
        }
    }
}

#[cold]
fn by_entity(state: u16, y: i32, who: &Who) -> &'static [[f32; 6]] {
    if who.placing {
        return &[];
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Bamboo and dripstone stand beside the middle of their block, elsewhere in each column.
    #[test]
    fn shapes_that_move_with_the_place() {
        let at = |name: &str, props: &[(&str, &str)], p: [i32; 3]| {
            let state = props.iter().fold(registry().block(name).unwrap().default, |s, (k, v)| crate::game::kind::set_str(s, k, v));
            placed(state, p, &Who::NONE).local().next().unwrap()
        };
        // (From a vanilla server's own `getCollisionShape`.)
        assert_eq!(at("bamboo", &[], [0; 3]), [0.15625, 0.0, 0.15625, 0.34375, 1.0, 0.34375]);
        assert_eq!(at("bamboo", &[], [7, 3, 5]), [0.5562500059604645, 0.0, 0.18958333507180214, 0.7437500059604645, 1.0, 0.37708333507180214]);
        for name in ["pointed_dripstone", "sulfur_spike"] {
            assert_eq!(at(name, &[("thickness", "base")], [7, 3, 5]), [0.25, 0.0, 0.0, 1.0, 1.0, 0.75]);
        }
        assert_eq!(at("oak_fence", &[], [7, 3, 5]), [0.375, 0.0, 0.375, 0.625, 1.5, 0.625]);
    }
}
