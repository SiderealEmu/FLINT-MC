//! What is solid about a moving structure (plugin API 0.55): upright cubes that stand in for
//! its blocks.
//!
//! What players and mobs run into is always an upright box, and what a client can be made to
//! run into, by a server alone, is an upright cube. So a block that is whole is one cube, and
//! any other as many half blocks as its shape reaches into: a slab is four, stairs are six, a
//! fence is one cube with four small ones on top (nobody jumps over it). Flat things (carpets,
//! plates) are not solid. A block that stands askew, as the structure turns, is the same cubes
//! round where they are now, still upright.

use crate::data::blocks::{flag, registry};
use crate::game::physics::Aabb;
use crate::game::turn::{self, Quat};
use std::collections::BTreeMap;
use std::sync::Arc;

/// A cube of a block: its middle, from the block's, and how big it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cube {
    pub at: [f64; 3],
    pub size: f64,
}

/// One cube of a structure where it is now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    /// The block it is of, as places of a structure go.
    pub at: [i32; 3],
    /// Which of that block's cubes.
    pub nth: u8,
    pub size: f64,
    pub bb: Aabb,
}

/// How far a shape has to reach into half a block to fill it: a fence's post reaches a
/// sixteenth and more into each quarter, a bed's mattress a sixteenth above the middle.
const INTO: [f64; 3] = [0.05, 0.12, 0.05];
/// Anything flatter is stepped over.
const FLAT: f64 = 0.12;

/// The cubes a block of a structure is solid as.
pub fn cubes(state: u16) -> Vec<Cube> {
    let reg = registry();
    let info = reg.info(state);
    if info.has(flag::SHAPE_BY_ENTITY) && reg.block_of(state).name == "powder_snow" {
        return Vec::new();
    }
    let shape = &reg.shapes[info.shape as usize];
    // Halves of the block, and of the one above it (fences and walls reach into that).
    let filled = |c: [usize; 3]| {
        shape.iter().any(|b| {
            let tall = (b[4] - b[1]) as f64 >= FLAT;
            tall && (0..3).all(|i| {
                let low = c[i] as f64 / 2.0;
                (b[i + 3] as f64).min(low + 0.5) - (b[i] as f64).max(low) >= INTO[i]
            })
        })
    };
    let halves = |up: usize| (0..8).map(move |i| [i & 1, up * 2 + (i >> 1 & 1), i >> 2 & 1]);
    let mut out = Vec::new();
    for up in 0..2 {
        let there: Vec<[usize; 3]> = halves(up).filter(|&c| filled(c)).collect();
        if there.len() == 8 {
            out.push(Cube { at: [0.0, up as f64, 0.0], size: 1.0 });
        } else {
            out.extend(there.into_iter().map(|c| Cube { at: c.map(|v| v as f64 / 2.0 - 0.25), size: 0.5 }));
        }
    }
    out
}

/// All that is solid about a structure, as it was before any turn.
#[derive(Debug, Default)]
pub struct Shape {
    blocks: BTreeMap<[i32; 3], Vec<Cube>>,
    /// The lowest and the highest place there is one at, each way.
    room: [[i32; 3]; 2],
}

/// A structure that is solid, where it is and as it stands.
#[derive(Clone, Copy, Debug)]
pub struct Stands<'a> {
    pub shape: &'a Shape,
    /// The middle of the block it turns round.
    pub pos: [f64; 3],
    pub turn: Quat,
}

impl Shape {
    pub fn new(blocks: impl Iterator<Item = ([i32; 3], u16)>) -> Shape {
        let mut known: BTreeMap<u16, Vec<Cube>> = BTreeMap::new();
        let mut all = BTreeMap::new();
        for (at, state) in blocks {
            let c = known.entry(state).or_insert_with(|| cubes(state));
            if !c.is_empty() {
                all.insert(at, c.clone());
            }
        }
        let end = |f: fn(i32, i32) -> i32| std::array::from_fn(|i| all.keys().map(|at| at[i]).reduce(f).unwrap_or(0));
        Shape { room: [end(i32::min), end(i32::max)], blocks: all }
    }

    /// How high the block there is, for those who stand on it (0: nothing to stand on).
    pub fn tall(&self, at: [i32; 3]) -> f32 {
        self.blocks.get(&at).map_or(0.0, |l| l.iter().map(|c| c.at[1] + c.size).fold(0.0, f64::max) as f32)
    }

    /// How far any of it is from the middle of the structure, at most.
    pub fn radius(&self) -> f64 {
        let far = |i: usize| self.room[0][i].abs().max(self.room[1][i].abs()) as f64 + 1.5;
        (0..3).map(|i| far(i).powi(2)).sum::<f64>().sqrt()
    }
}

impl Stands<'_> {
    /// Each cube that reaches into `area` goes to `f`.
    pub fn each_in(&self, area: &Aabb, mut f: impl FnMut(Block)) {
        // Which places can reach in there, in the structure's own frame.
        let back = turn::undone(self.turn);
        let half: [f64; 3] = std::array::from_fn(|i| (area.max[i] - area.min[i]) / 2.0);
        let middle = turn::turned(back, std::array::from_fn(|i| (area.min[i] + area.max[i]) / 2.0 - self.pos[i]));
        let sides: [[f64; 3]; 3] = std::array::from_fn(|i| turn::turned(back, std::array::from_fn(|k| if k == i { half[i] } else { 0.0 })));
        // (A cube reaches 0.87 blocks from its middle as it turns, and a fence's top is one
        // above its block's.)
        let reach: [f64; 3] = std::array::from_fn(|k| sides.iter().map(|s| s[k].abs()).sum::<f64>() + 1.9);
        let [low, high] = self.shape.room;
        let from: [i32; 3] = std::array::from_fn(|i| ((middle[i] - reach[i]).ceil() as i32).max(low[i]));
        let to: [i32; 3] = std::array::from_fn(|i| ((middle[i] + reach[i]).floor() as i32).min(high[i]));
        if (0..3).any(|i| from[i] > to[i]) {
            return;
        }
        let mut one = |at: &[i32; 3], cubes: &[Cube]| {
            for (nth, c) in cubes.iter().enumerate() {
                let m = turn::turned(self.turn, std::array::from_fn(|i| at[i] as f64 + c.at[i]));
                let h = c.size / 2.0;
                let bb = Aabb { min: std::array::from_fn(|i| self.pos[i] + m[i] - h), max: std::array::from_fn(|i| self.pos[i] + m[i] + h) };
                if bb.intersects(area) {
                    f(Block { at: *at, nth: nth as u8, size: c.size, bb });
                }
            }
        };
        let cells = (0..3).map(|i| (to[i] - from[i] + 1) as usize).product::<usize>();
        if cells > self.shape.blocks.len() {
            let near = self.shape.blocks.iter().filter(|(at, _)| (0..3).all(|i| (from[i]..=to[i]).contains(&at[i])));
            near.for_each(|(at, c)| one(at, c));
            return;
        }
        for x in from[0]..=to[0] {
            for y in from[1]..=to[1] {
                for (at, c) in self.shape.blocks.range([x, y, from[2]]..=[x, y, to[2]]) {
                    one(at, c);
                }
            }
        }
    }
}

/// A solid structure as the mobs and items of a level run into it (`Scene::ships`).
#[derive(Clone, Debug)]
pub struct Ship {
    pub shape: Arc<Shape>,
    pub pos: [f64; 3],
    pub turn: Quat,
}

impl Ship {
    /// The boxes of it that reach into `area`.
    pub fn boxes(&self, area: &Aabb, out: &mut Vec<Aabb>) {
        Stands { shape: &self.shape, pos: self.pos, turn: self.turn }.each_in(area, |b| out.push(b.bb));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::turn::NO_TURN;

    fn state(name: &str) -> u16 {
        let (name, props) = name.split_once('[').unwrap_or((name, ""));
        let value = |k: &str| props.trim_end_matches(']').split(',').find_map(|p| p.split_once('=').filter(|p| p.0 == k)).map(|p| p.1);
        crate::data::blocks::registry().state(name, value).unwrap()
    }

    fn sizes(name: &str) -> (usize, usize) {
        let c = cubes(state(name));
        (c.iter().filter(|c| c.size == 1.0).count(), c.iter().filter(|c| c.size == 0.5).count())
    }

    #[test]
    fn blocks_are_whole_or_halves() {
        for (name, want) in [
            ("stone", (1, 0)),
            ("chest", (1, 0)),
            ("stone_slab[type=bottom]", (0, 4)),
            ("stone_slab[type=double]", (1, 0)),
            ("oak_stairs[facing=east,half=bottom,shape=straight]", (0, 6)),
            ("oak_fence", (1, 4)),
            ("glass_pane[north=true,south=true]", (1, 0)),
            ("white_bed[part=foot]", (0, 4)),
            ("oak_door[facing=east,open=false]", (0, 4)),
            ("white_carpet", (0, 0)),
            ("lever", (0, 0)),
            ("water", (0, 0)),
            ("torch", (0, 0)),
        ] {
            assert_eq!(sizes(name), want, "{name}");
        }
        let top = cubes(state("stone_slab[type=top]"));
        assert!(top.len() == 4 && top.iter().all(|c| c.at[1] == 0.25), "{top:?}");
    }

    fn found(shape: &Shape, pos: [f64; 3], turn: Quat, area: Aabb) -> Vec<([i32; 3], u8, [f64; 3])> {
        let mut out = Vec::new();
        Stands { shape, pos, turn }.each_in(&area, |b| out.push((b.at, b.nth, b.bb.min.map(|v| (v * 1000.0).round() / 1000.0))));
        out.sort_by_key(|b| (b.0, b.1));
        out
    }

    /// Only the cubes in the area, where the structure is and as it stands.
    #[test]
    fn cubes_go_where_the_structure_is() {
        let floor = (-3..=3).flat_map(|x| (-3..=3).map(move |z| ([x, 0, z], state("stone"))));
        let s = Shape::new(floor.chain([([2, 1, 0], state("stone_slab[type=bottom]")), ([0, 1, 3], state("white_carpet"))]));
        let (s, at) = (&s, [10.5, 64.5, 0.5]);
        let feet = Aabb::at([10.5, 65.0, 0.5], 0.6, 1.8);
        assert!(found(s, at, NO_TURN, feet).is_empty(), "touching is not in");
        assert_eq!(found(s, at, NO_TURN, feet.offset([0.0, -0.1, 0.0])), [([0, 0, 0], 0, [10.0, 64.0, 0.0])]);
        // Two blocks to the east there is a slab on the floor.
        let east = found(s, at, NO_TURN, Aabb::at([12.2, 65.0, 0.2], 0.2, 1.8));
        assert_eq!(east, [([2, 1, 0], 0, [12.0, 65.0, 0.0])]);
        // A quarter turn round the upright axis takes it to the north.
        let north = turn::about([0.0, 1.0, 0.0], 90.0).unwrap();
        let there = found(s, at, north, Aabb::at([10.7, 65.0, -1.3], 0.2, 1.8));
        assert_eq!(there.len(), 1);
        assert_eq!((there[0].0, there[0].2), ([2, 1, 0], [10.5, 65.0, -1.5]));
        // Moved, and everything at once.
        assert_eq!(found(s, [0.5, 0.5, 0.5], NO_TURN, Aabb { min: [-90.0; 3], max: [90.0; 3] }).len(), 49 + 4);
        assert!(found(s, [0.5, 0.5, 0.5], NO_TURN, feet).is_empty());
    }
}
