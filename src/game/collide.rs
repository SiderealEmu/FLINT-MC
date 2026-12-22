//! Block collision shapes that depend on who runs into the block (vanilla
//! `EntityCollisionContext`). Scaffolding carries what stands on top of it and lets everything
//! else through; powder snow carries light mobs, leather boots and falling blocks, and catches
//! what falls far. Every other block has one shape for all, read straight from the registry.

use super::inventory;
use super::mob::{Mob, motion};
use super::physics::Aabb;
use super::player::Player;
use crate::data::blocks::{flag, registry};
use crate::data::outlines;
use crate::world::border::Edges;
use std::sync::OnceLock;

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

/// Where vanilla cuts the collision shape of a state into cells, along x, y and z
/// (`VoxelShape.getCoords`), or None for a shape in one piece.
fn cuts(state: u16) -> Option<&'static [Vec<f32>; 3]> {
    struct Grids {
        grids: Vec<[Vec<f32>; 3]>,
        of: Vec<u16>,
    }
    static G: OnceLock<Grids> = OnceLock::new();
    let g = G.get_or_init(|| {
        static RAW: &[u8] = include_bytes!("../../assets/shape_grids.bin");
        let mut out = Vec::new();
        assert!(crate::net::deflate::inflate(false, RAW, &mut out, 1 << 20), "shape_grids.bin");
        let mut at = 0;
        let mut take = |n: usize| {
            at += n;
            &out[at - n..at]
        };
        let count = u16::from_le_bytes(take(2).try_into().unwrap());
        let grids = (0..count)
            .map(|_| {
                std::array::from_fn(|_| {
                    let n = take(1)[0] as usize;
                    take(4 * n).chunks(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect()
                })
            })
            .collect();
        let states = u32::from_le_bytes(take(4).try_into().unwrap()) as usize;
        let mut of = take(2 * states).chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        // Blocks plugins add are cut like the block they have the form of.
        registry().extend_forms(&mut of);
        Grids { grids, of }
    });
    match g.of.get(state as usize) {
        None | Some(0) => None,
        Some(&i) => Some(&g.grids[i as usize]),
    }
}

/// What more is in the way of something with the box `from` that is caught inside the block at
/// `p`: a vanilla shape stops it at the next cell the shape fills (`VoxelShape.collide`), not
/// only at the shape's outside. So an anvil that lands on a boat holds it by the anvil's neck.
/// Pushes the cells that touch `area`.
pub fn cells_around(state: u16, p: [i32; 3], from: &Aabb, area: &Aabb, out: &mut Vec<Aabb>) {
    let reg = registry();
    let info = reg.info(state);
    if info.has(flag::SHAPE_BY_ENTITY) {
        return;
    }
    let shape = shape_at(state, p);
    if inside(shape, p, from)
        && let Some(cuts) = cuts(state)
    {
        if info.has(flag::SHAPE_BY_PLACE) {
            let d = beside_origin(state, outlines::parts(p));
            let moved = std::array::from_fn(|a| cuts[a].iter().map(|c| (*c as f64 + d[a]) as f32).collect());
            return cells(shape, &moved, p, area, out);
        }
        cells(shape, cuts, p, area, out);
    }
}

/// The boxes vanilla makes of a shape (`VoxelShape.optimize`, `forAllBoxes`): each as long as it
/// gets along z, then x, then y.
fn merged(shape: &[[f32; 6]]) -> Vec<[f32; 6]> {
    let edges: [Vec<f32>; 3] = std::array::from_fn(|a| {
        let mut e: Vec<f32> = shape.iter().flat_map(|b| [b[a], b[a + 3]]).collect();
        e.sort_by(f32::total_cmp);
        e.dedup();
        e
    });
    let [nx, ny, nz] = [0, 1, 2].map(|a| edges[a].len().saturating_sub(1));
    let at = |x: usize, y: usize, z: usize| (y * nx + x) * nz + z;
    let mut full = vec![false; nx * ny * nz];
    for (x, y, z) in (0..nx).flat_map(|x| (0..ny).flat_map(move |y| (0..nz).map(move |z| (x, y, z)))) {
        let lo = [edges[0][x], edges[1][y], edges[2][z]];
        full[at(x, y, z)] = shape.iter().any(|b| (0..3).all(|a| b[a] <= lo[a] && lo[a] < b[a + 3]));
    }
    let mut out = Vec::new();
    for (y, x) in (0..ny).flat_map(|y| (0..nx).map(move |x| (y, x))) {
        let mut z = 0;
        while z < nz {
            if !full[at(x, y, z)] {
                z += 1;
                continue;
            }
            let z1 = (z..nz).find(|&e| !full[at(x, y, e)]).unwrap_or(nz);
            let x1 = (x + 1..nx).find(|&e| (z..z1).any(|z| !full[at(e, y, z)])).unwrap_or(nx);
            let y1 = (y + 1..ny).find(|&e| (x..x1).any(|x| (z..z1).any(|z| !full[at(x, e, z)]))).unwrap_or(ny);
            for (x, y, z) in (x..x1).flat_map(|x| (y..y1).flat_map(move |y| (z..z1).map(move |z| (x, y, z)))) {
                full[at(x, y, z)] = false;
            }
            out.push([edges[0][x], edges[1][y], edges[2][z], edges[0][x1], edges[1][y1], edges[2][z1]]);
            z = z1;
        }
    }
    out
}

/// `cells_around` for a shape put together from `shape` just now, as that of a block a piston
/// moves is: a box is cut in halves, quarters or eighths where its edges fit that
/// (`Shapes.create`), and all of them where one is.
pub fn cells_around_boxes(shape: &[[f32; 6]], p: [i32; 3], from: &Aabb, area: &Aabb, out: &mut Vec<Aabb>) {
    if !inside(shape, p, from) {
        return;
    }
    let shape = &merged(shape);
    let mut cuts: [Vec<f32>; 3] = Default::default();
    for b in shape {
        let parts = [0, 1, 2].map(|a| {
            let fits = |n: &f32| b[a] >= 0.0 && b[a + 3] <= 1.0 && (b[a] * n).fract() == 0.0 && (b[a + 3] * n).fract() == 0.0;
            [1.0, 2.0, 4.0, 8.0].into_iter().find(fits)
        });
        for a in 0..3 {
            match parts {
                [Some(x), Some(y), Some(z)] => {
                    let n = [x, y, z][a];
                    cuts[a].extend((0..=n as i32).map(|i| i as f32 / n));
                }
                _ => cuts[a].extend([b[a], b[a + 3]]),
            }
        }
    }
    for c in &mut cuts {
        c.sort_by(f32::total_cmp);
        c.dedup();
    }
    cells(shape, &cuts, p, area, out);
}

/// Whether something with the box `from` is caught inside a block at `p`.
fn inside(shape: &[[f32; 6]], p: [i32; 3], from: &Aabb) -> bool {
    shape.iter().any(|b| (0..3).all(|a| from.min[a] + 1.0e-7 < p[a] as f64 + b[a + 3] as f64 && from.max[a] - 1.0e-7 > p[a] as f64 + b[a] as f64))
}

/// What the collision shape of `new` at `p` has that that of `old` has not
/// (`BooleanOp.ONLY_SECOND`), in pieces.
pub fn added(old: u16, new: u16, p: [i32; 3]) -> Vec<Aabb> {
    let (before, after) = (shape_at(old, p), shape_at(new, p));
    let mut cuts: [Vec<f32>; 3] = std::array::from_fn(|a| before.iter().chain(after).flat_map(|b| [b[a], b[a + 3]]).collect());
    for c in &mut cuts {
        c.sort_by(f32::total_cmp);
        c.dedup();
    }
    let mut out = Vec::new();
    let everywhere = Aabb { min: [f64::NEG_INFINITY; 3], max: [f64::INFINITY; 3] };
    cells(after, &cuts, p, &everywhere, &mut out);
    out.retain(|c| {
        let mid: [f64; 3] = std::array::from_fn(|a| (c.min[a] + c.max[a]) / 2.0 - p[a] as f64);
        !before.iter().any(|b| (0..3).all(|a| (b[a] as f64) < mid[a] && mid[a] < b[a + 3] as f64))
    });
    out
}

/// Pushes the filled cells of a shape that touch `area`.
fn cells(shape: &[[f32; 6]], cuts: &[Vec<f32>; 3], p: [i32; 3], area: &Aabb, out: &mut Vec<Aabb>) {
    let near: [Vec<[f32; 2]>; 3] = std::array::from_fn(|a| {
        let touches = |c: &[f32; 2]| p[a] as f64 + c[0] as f64 <= area.max[a] && p[a] as f64 + c[1] as f64 >= area.min[a];
        cuts[a].windows(2).map(|w| [w[0], w[1]]).filter(touches).collect()
    });
    for x in &near[0] {
        for y in &near[1] {
            for z in &near[2] {
                let mid = [(x[0] + x[1]) / 2.0, (y[0] + y[1]) / 2.0, (z[0] + z[1]) / 2.0];
                if shape.iter().any(|b| (0..3).all(|a| b[a] < mid[a] && mid[a] < b[a + 3])) {
                    let at = |i: usize| [p[0] as f64 + x[i] as f64, p[1] as f64 + y[i] as f64, p[2] as f64 + z[i] as f64];
                    out.push(Aabb { min: at(0), max: at(1) });
                }
            }
        }
    }
}

/// The collision boxes `who` meets of a block in state `state` at `p`.
#[inline]
pub fn boxes(state: u16, p: [i32; 3], who: &Who) -> &'static [[f32; 6]] {
    let reg = registry();
    let info = reg.info(state);
    if !info.has(flag::SHAPE_BY_ENTITY | flag::SHAPE_BY_PLACE) {
        &reg.shapes[info.shape as usize]
    } else if info.has(flag::SHAPE_BY_PLACE) {
        shifted(state, p)
    } else {
        by_entity(state, p[1], who)
    }
}

/// The collision boxes of a block at `p` for whoever there is no telling (scaffolding and
/// powder snow as the registry has them).
#[inline]
pub fn shape_at(state: u16, p: [i32; 3]) -> &'static [[f32; 6]] {
    let reg = registry();
    let info = reg.info(state);
    if info.has(flag::SHAPE_BY_PLACE) { shifted(state, p) } else { &reg.shapes[info.shape as usize] }
}

/// How much further a block is moved by its position (`outlines::parts`) than at 0 0 0, where the
/// registry's shapes were taken.
fn beside_origin(state: u16, parts: [usize; 3]) -> [f64; 3] {
    let (there, here) = (outlines::offset_of(state, outlines::parts([0; 3])), outlines::offset_of(state, parts));
    std::array::from_fn(|a| here[a] - there[a])
}

/// Bamboo, dripstone and the like, whose collision shape is moved like their outline
/// (`SHAPE_COLLISION.move(state.getOffset(pos))`): one of 16 x 16 places, all made at first use.
#[cold]
fn shifted(state: u16, p: [i32; 3]) -> &'static [[f32; 6]] {
    type Places = Vec<Vec<[f32; 6]>>;
    static T: OnceLock<std::collections::HashMap<u16, Places>> = OnceLock::new();
    let t = T.get_or_init(|| {
        let reg = registry();
        let states = (0..reg.state_count() as u16).filter(|&s| reg.info(s).has(flag::SHAPE_BY_PLACE));
        states
            .map(|s| {
                let at = |i: usize| {
                    let d = beside_origin(s, [i & 15, 0, i >> 4]);
                    let shape = &reg.shapes[reg.info(s).shape as usize];
                    shape.iter().map(|b| std::array::from_fn(|k| (b[k] as f64 + d[k % 3]) as f32)).collect()
                };
                (s, (0..256).map(at).collect())
            })
            .collect()
    });
    let [x, _, z] = outlines::parts(p);
    &t[&state][x | z << 4]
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

    /// The base of a piston whose arm comes back is cut in eighths around the arm, so a cart
    /// that starts in it only gets 0.105 of a block far (from vanilla 26.4.1).
    #[test]
    fn piston_with_its_arm() {
        let shape = [[0.0, 0.25, 0.0, 1.0, 1.0, 1.0], [0.0, -1.0, 0.0, 1.0, -0.75, 1.0], [0.375, -0.75, 0.375, 0.625, 0.25, 0.625]];
        let cart = Aabb { min: [0.23, 0.019, -0.212], max: [1.21, 0.719, 0.768] };
        let mv = [-0.4, 0.0, 0.0];
        let mut boxes = Vec::new();
        cells_around_boxes(&shape, [0; 3], &cart, &motion::expand_towards(&cart, mv), &mut boxes);
        let got = motion::collide_with(mv, &cart, &boxes);
        assert!((got[0] + 0.105).abs() < 1.0e-9, "{got:?}");
        // The boxes the registry has are already as vanilla makes them.
        let reg = registry();
        for name in ["composter", "anvil", "hopper", "cauldron", "lectern", "oak_stairs"] {
            let shape = &reg.shapes[reg.info(crate::game::kind::default_state(name)).shape as usize];
            assert_eq!(merged(shape), **shape, "{name}");
        }
    }
}
