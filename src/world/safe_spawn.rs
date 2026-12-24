//! Safe places to appear at in land that plugins had a hand in.
//!
//! Vanilla puts new players, and those who come back without a bed, on top of whatever stands
//! in a column near the world spawn, leaves too (`PlayerSpawnFinder`). In vanilla's own land
//! that is a tree of a few blocks. Plugins make trees of thirty and pillars of rock of a
//! hundred, with no way down. So where plugins shape the land, a place has to be on the
//! ground, dry, away from fire and lava, and one must be able to walk away from it. Worlds
//! without such plugins go on as vanilla has it.

use super::chunk::HM_MOTION_BLOCKING;
use super::worldgen::feature::added::VEGETAL_DECORATION;
use super::worldgen::terrain::Generator;
use super::{ChunkPos, World, pipeline, ready};
use crate::data::blocks::{flag, registry};
use crate::data::reloaded::BlockTag;
use crate::game::mob::blocks::{PathType, path_type};
use crate::game::mob::view::{has_shape, shape_top};
use rustc_hash::FxHashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;

type P = [i32; 3];

/// How far one must be able to walk from a safe place, in blocks: further than a treetop or a
/// pillar of rock is wide.
const WALK: i32 = 16;
/// The deepest step down that does not hurt.
const STEP_DOWN: i32 = 3;
/// How far from the world spawn to look when there is nothing safe right around it, and how
/// far apart the columns are that are looked at then.
const FAR: i32 = 64;
const APART: i32 = 4;

/// How much is asked of a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Safe {
    /// Open sky above, and a way to walk off.
    Open,
    /// The same on the ground below a tree.
    BelowTrees,
    /// Dry ground that is no tree, whether or not there is a way off: an island, or a platform
    /// somebody built.
    Dry,
}

/// Whether plugins have a say in what new land looks like from above.
pub(super) fn shaped_by_plugins(p: Option<&Arc<pipeline::Pipeline>>) -> bool {
    p.is_some_and(|p| by_generator(&p.generator) || crate::game::plugin_packs::get().iter().any(|p| p.shapes_land()))
}

/// A plugin makes the land itself, or grows something of its own on it. (Ores change nothing
/// about where one can stand.)
fn by_generator(g: &Generator) -> bool {
    g.own.is_some() || g.added.iter().any(|a| a.step == VEGETAL_DECORATION)
}

fn is_leaves(state: u16) -> bool {
    static LEAVES: BlockTag = BlockTag::new("leaves");
    LEAVES.has(registry().block_index(state))
}

/// Part of a tree, a huge mushroom or a huge fungus.
fn is_tree(state: u16) -> bool {
    static LOGS: BlockTag = BlockTag::new("logs");
    static WART: BlockTag = BlockTag::new("wart_blocks");
    let r = registry();
    let b = r.block_index(state);
    is_leaves(state)
        || LOGS.has(b)
        || WART.has(b)
        || matches!(r.block_of(state).name, "brown_mushroom_block" | "red_mushroom_block" | "mushroom_stem" | "mangrove_roots" | "shroomlight")
}

fn hurts(state: u16) -> bool {
    matches!(path_type(state), PathType::Lava | PathType::Fire | PathType::Damaging | PathType::DamageCautious | PathType::PowderSnow)
}

fn has_fluid(state: u16) -> bool {
    registry().info(state).has(flag::HAS_FLUID)
}

impl World {
    /// Whether places to appear at have to be safe ones here: plugins shape the land.
    pub fn wants_safe_spawns(&self) -> bool {
        self.safe_spawns.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub fn want_safe_spawns(&self, on: bool) {
        self.safe_spawns.store(on, Ordering::Relaxed);
    }

    /// The place on the ground of a column, if it is as safe as asked.
    pub fn safe_spot(&self, x: i32, z: i32, how: Safe) -> Option<P> {
        let (p, below_tree) = self.ground(x, z)?;
        if below_tree != (how == Safe::BelowTrees) || !self.fits(p) {
            return None;
        }
        // Fire and lava do not only hurt who stands in them.
        let near = (-2..=2).any(|dx| (-2..=2).any(|dz| (-1..=1).any(|dy| matches!(path_type(self.get_block(x + dx, p[1] + dy, z + dz)), PathType::Lava | PathType::Fire))));
        let fine = !near && (-1..=1).all(|dy| !hurts(self.get_block(x, p[1] + dy, z)));
        (fine && (how == Safe::Dry || self.leads_away(p))).then_some(p)
    }

    /// The safe place nearest to a column, a little further away.
    pub fn safe_spot_near(&self, x: i32, z: i32) -> Option<P> {
        (0..=FAR / APART).find_map(|r| {
            let ring = move || (-r..=r).flat_map(move |dz| (-r..=r).map(move |dx| (dx, dz))).filter(move |(dx, dz)| dx.abs().max(dz.abs()) == r);
            [Safe::Open, Safe::BelowTrees].into_iter().find_map(|how| {
                // (The land there may still have to be made: the rest of the search is for nothing.)
                ring().take_while(|_| !ready::missed()).find_map(|(dx, dz)| self.safe_spot(x + dx * APART, z + dz * APART, how))
            })
        })
    }

    /// The first safe place of a chunk, for the spawn of a new world.
    pub(super) fn safe_spawn_in_chunk(&self, pos: ChunkPos) -> Option<(i32, i32, i32)> {
        [Safe::Open, Safe::BelowTrees].into_iter().find_map(|how| {
            (0..256).find_map(|i| self.safe_spot(pos.x * 16 + i / 16, pos.z * 16 + i % 16, how)).map(|[x, y, z]| (x, y, z))
        })
    }

    /// The spawn a world had before Flint looked for safe ones can be on top of a tree. Where
    /// it is to be then.
    pub(super) fn down_from_the_tree(&self, [x, y, z]: P) -> Option<P> {
        let below = self.get_block(x, y - 1, z);
        // (Leaves that somebody placed stay for ever: that is where the owner wants it.)
        if !is_leaves(below) || registry().prop(below, "persistent") == Some("true") {
            return None;
        }
        self.safe_spot_near(x, z)
    }

    /// Whether a place to stand has a tree above it.
    pub fn below_tree(&self, p: P) -> bool {
        self.fits(p) && !is_tree(self.get_block(p[0], p[1] - 1, p[2])) && self.ground(p[0], p[2]) == Some((p, true))
    }

    /// Where the ground of a column is, below any trees, and whether there are any. None in
    /// water, and where there is none.
    fn ground(&self, x: i32, z: i32) -> Option<(P, bool)> {
        let r = registry();
        self.read_chunk(ChunkPos::of_block(x, z), |c| {
            let mut below_tree = false;
            let mut y = c.top(HM_MOTION_BLOCKING, x, z).min(c.dim.max_y() - 1);
            while y >= c.dim.min_y() {
                let s = c.at(x, y, z);
                if has_fluid(s) {
                    return None;
                }
                if is_tree(s) {
                    below_tree = true;
                } else if r.shapes[r.info(s).shape as usize].iter().any(|b| b[4] >= 1.0 && b[0] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[5] >= 1.0) {
                    return Some(([x, y + 1, z], below_tree));
                }
                y -= 1;
            }
            None
        })
    }

    /// Whether a player has room there, in the dry.
    fn fits(&self, [x, y, z]: P) -> bool {
        [y, y + 1].into_iter().all(|y| {
            let s = self.get_block(x, y, z);
            !has_shape(s) && !has_fluid(s)
        })
    }

    /// Whether one can walk (or swim) some way from there, without a jump that hurts.
    fn leads_away(&self, from: P) -> bool {
        let mut seen: FxHashSet<P> = FxHashSet::default();
        let mut next = vec![from];
        seen.insert(from);
        while let Some(p) = next.pop() {
            if (p[0] - from[0]).abs().max((p[2] - from[2]).abs()) >= WALK {
                return true;
            }
            if ready::missed() {
                return false;
            }
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if let Some(to) = self.step(p, dx, dz).filter(|to| seen.insert(*to)) {
                    next.push(to);
                }
            }
        }
        false
    }

    /// Where a step to the side leads.
    fn step(&self, [x, y, z]: P, dx: i32, dz: i32) -> Option<P> {
        let (tx, tz) = (x + dx, z + dz);
        if !has_shape(self.get_block(x, y + 2, z)) && self.holds([tx, y + 1, tz]) {
            return Some([tx, y + 1, tz]);
        }
        if has_shape(self.get_block(tx, y + 1, tz)) {
            return None;
        }
        for ty in (y - STEP_DOWN..=y).rev() {
            if self.holds([tx, ty, tz]) {
                return Some([tx, ty, tz]);
            }
            if has_shape(self.get_block(tx, ty, tz)) {
                return None;
            }
        }
        None
    }

    /// Whether one can be there: on something that is no tree, or in water.
    fn holds(&self, [x, y, z]: P) -> bool {
        let [below, feet, head] = [y - 1, y, y + 1].map(|y| self.get_block(x, y, z));
        if has_shape(head) || has_fluid(head) || shape_top(feet) > 0.5 || [below, feet, head].into_iter().any(hurts) || is_tree(below) {
            return false;
        }
        let top = shape_top(below);
        has_shape(feet) || has_fluid(feet) || has_fluid(below) || has_shape(below) && top <= 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::worldgen::biome::{Source, preset};
    use crate::world::worldgen::feature::added;

    fn world(name: &str) -> (Arc<World>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("flint-safe-spawn-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        (World::open(&dir, 1, 256).unwrap(), dir)
    }

    fn fill(w: &World, name: &str, [x0, y0, z0]: P, [x1, y1, z1]: P) {
        let s = registry().block(name).unwrap().default;
        for (x, y, z) in (x0..=x1).flat_map(|x| (y0..=y1).flat_map(move |y| (z0..=z1).map(move |z| (x, y, z)))) {
            w.set_block(x, y, z, s);
        }
    }

    #[test]
    fn what_a_safe_place_is() {
        // (Flat land: the grass is at -61.)
        let (w, dir) = world("what");
        assert!(!w.wants_safe_spawns(), "no plugin shapes the land");
        let all = |x, z| [Safe::Open, Safe::BelowTrees, Safe::Dry].map(|how| w.safe_spot(x, z, how).map(|p| p[1]));
        assert_eq!(all(8, 8), [Some(-60), None, Some(-60)]);
        // A tree of thirty blocks: the ground below its leaves will do, its top never.
        fill(&w, "oak_leaves", [0, -32, 0], [16, -30, 16]);
        fill(&w, "oak_log", [8, -60, 8], [8, -30, 8]);
        assert_eq!(all(4, 4), [None, Some(-60), None]);
        assert_eq!(all(8, 8), [None; 3], "in the trunk");
        assert!(w.below_tree([4, -60, 4]) && !w.below_tree([4, -29, 4]) && !w.below_tree([20, -60, 4]));
        // A pillar of rock: dry, but there is no way down.
        fill(&w, "stone", [40, -60, 40], [46, -20, 46]);
        assert_eq!(all(43, 43), [None, None, Some(-19)]);
        // With steps there is one.
        for i in 0..41 {
            fill(&w, "stone", [47 + i, -60, 43], [47 + i, -21 - i, 43]);
        }
        assert_eq!(all(43, 43), [Some(-19), None, Some(-19)]);
        // A pit that is too deep, water, lava close by and a cactus.
        fill(&w, "air", [60, -63, 0], [62, -61, 2]);
        assert_eq!(all(61, 1)[0], None);
        fill(&w, "water", [70, -61, 0], [72, -61, 2]);
        assert_eq!(all(71, 1), [None; 3]);
        fill(&w, "lava", [80, -61, 0], [80, -61, 0]);
        assert_eq!((all(82, 0), all(83, 0)[0]), ([None; 3], Some(-60)));
        fill(&w, "sweet_berry_bush", [90, -60, 0], [90, -60, 0]);
        assert_eq!(all(90, 0), [None; 3]);
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_nearest_safe_place_and_down_from_a_tree() {
        let (w, dir) = world("near");
        // A pond of forty blocks, and one tree in it.
        fill(&w, "water", [-20, -61, -20], [20, -61, 20]);
        fill(&w, "oak_log", [0, -61, 0], [0, -31, 0]);
        fill(&w, "oak_leaves", [-3, -30, -3], [3, -30, 3]);
        let near = w.safe_spot_near(0, 0).unwrap();
        assert!(near[1] == -60 && near[0].abs().max(near[2].abs()) == 24, "{near:?}");
        assert_eq!(w.down_from_the_tree([0, -29, 0]), Some(near));
        assert_eq!(w.down_from_the_tree([30, -60, 30]), None, "on the ground");
        let placed = registry().state("oak_leaves", |k| (k == "persistent").then_some("true")).unwrap();
        w.set_block(0, -30, 0, placed);
        assert_eq!(w.down_from_the_tree([0, -29, 0]), None, "somebody built that");
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plugins_that_shape_the_land() {
        let mut g = Generator::new("overworld", Source::MultiNoise(preset("overworld").unwrap()), 1, -64, 384).unwrap();
        assert!(!by_generator(&g));
        let json = serde_json::json!({"feature": {"type": "no_op", "config": {}}, "placement": []});
        for (step, expected) in [(added::UNDERGROUND_ORES, false), (added::VEGETAL_DECORATION, true)] {
            g.added = vec![Arc::new(added::Added::parse("t:x", "minecraft:overworld", step, &json, &[]).unwrap())];
            assert_eq!(by_generator(&g), expected, "ores do not change where one can stand");
        }
    }
}
