//! What is solid about a moving structure (plugin API 0.55): upright cubes that stand in for
//! its blocks.
//!
//! What players and mobs run into is always an upright box, and what a client can be made to
//! run into, by a server alone, is an upright cube. So a block that is whole is one cube, and
//! any other as many half blocks as its shape reaches into: a slab is four, stairs are six, a
//! fence is one cube with four small ones on top (nobody jumps over it). Flat things (carpets,
//! plates) are not solid. A block that stands askew, as the structure turns, is the same cubes
//! round where they are now, still upright.
//!
//! A row of such cubes that runs aslant is a saw to who walks along it. Clients can be given nothing
//! better, but mobs and things run into slimmer boxes there (`Stands::each_box`).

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
/// How wide the boxes are that mobs run into where a structure stands askew.
const SLIM: f64 = 0.25;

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

/// What there is of a structure, as it was before any turn, and what of it is solid.
#[derive(Debug, Default)]
pub struct Shape {
    /// Each block, as one of `kinds`.
    blocks: BTreeMap<[i32; 3], u16>,
    /// The blocks' states, and what each is solid as.
    kinds: Vec<(u16, Vec<Cube>)>,
    /// The lowest and the highest place there is a solid one at, each way.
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
        let mut known: BTreeMap<u16, u16> = BTreeMap::new();
        let (mut kinds, mut all) = (Vec::new(), BTreeMap::new());
        for (at, state) in blocks {
            let kind = known.entry(state).or_insert_with(|| {
                kinds.push((state, cubes(state)));
                kinds.len() as u16 - 1
            });
            all.insert(at, *kind);
        }
        let solid = || all.iter().filter(|(_, k)| !kinds[**k as usize].1.is_empty()).map(|(at, _)| at);
        let end = |f: fn(i32, i32) -> i32| std::array::from_fn(|i| solid().map(|at| at[i]).reduce(f).unwrap_or(0));
        Shape { room: [end(i32::min), end(i32::max)], blocks: all, kinds }
    }

    fn cubes_at(&self, kind: u16) -> &[Cube] {
        &self.kinds[kind as usize].1
    }

    /// The block there, solid or not. (None also for one that is shut in by others.)
    pub fn state(&self, at: [i32; 3]) -> Option<u16> {
        self.blocks.get(&at).map(|&k| self.kinds[k as usize].0)
    }

    /// How high the block there is, for those who stand on it (0: nothing to stand on).
    pub fn tall(&self, at: [i32; 3]) -> f32 {
        self.blocks.get(&at).map_or(0.0, |&k| self.cubes_at(k).iter().map(|c| c.at[1] + c.size).fold(0.0, f64::max) as f32)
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
        self.each_near(area, |at, nth, c, m| {
            let h = c.size / 2.0;
            let bb = Aabb { min: m.map(|v| v - h), max: m.map(|v| v + h) };
            if bb.intersects(area) {
                f(Block { at, nth, size: c.size, bb });
            }
        });
    }

    /// Each box in `area` that mobs and things run into. These are the cubes, or slim columns that come
    /// much nearer to the blocks' real sides while it stands upright, but askew.
    pub fn each_box(&self, area: &Aabb, mut f: impl FnMut(Aabb)) {
        let [x, z] = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]].map(|side| turn::turned(self.turn, side));
        let upright = x[1].abs() < 0.01 && z[1].abs() < 0.01;
        if !upright || x[0].abs().min(x[2].abs()) < 0.01 {
            return self.each_in(area, |b| f(b.bb));
        }
        self.each_near(area, |_, _, c, m| {
            let (tall, far) = (c.size / 2.0, c.size * 0.71);
            let half = [far, tall, far];
            if (0..3).any(|i| m[i] + half[i] <= area.min[i] || m[i] - half[i] >= area.max[i]) {
                return;
            }
            let n = (c.size / SLIM).round() as i32;
            let off = |i: i32| (i as f64 + 0.5) * SLIM - tall;
            for (i, k) in (0..n * n).map(|j| (off(j / n), off(j % n))) {
                let at = [m[0] + x[0] * i + z[0] * k, m[1], m[2] + x[2] * i + z[2] * k];
                let half = [SLIM / 2.0, tall, SLIM / 2.0];
                let bb = Aabb { min: std::array::from_fn(|i| at[i] - half[i]), max: std::array::from_fn(|i| at[i] + half[i]) };
                if bb.intersects(area) {
                    f(bb);
                }
            }
        });
    }

    /// Each cube that may reach into `area`: the block it is of, which of that one's, and where its
    /// middle is.
    fn each_near(&self, area: &Aabb, mut f: impl FnMut([i32; 3], u8, &Cube, [f64; 3])) {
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
                f(*at, nth as u8, c, std::array::from_fn(|i| self.pos[i] + m[i]));
            }
        };
        let cells = (0..3).map(|i| (to[i] - from[i] + 1) as usize).product::<usize>();
        if cells > self.shape.blocks.len() {
            let near = self.shape.blocks.iter().filter(|(at, _)| (0..3).all(|i| (from[i]..=to[i]).contains(&at[i])));
            near.for_each(|(at, &k)| one(at, self.shape.cubes_at(k)));
            return;
        }
        for x in from[0]..=to[0] {
            for y in from[1]..=to[1] {
                for (at, &k) in self.shape.blocks.range([x, y, from[2]]..=[x, y, to[2]]) {
                    one(at, self.shape.cubes_at(k));
                }
            }
        }
    }
}

/// A solid structure as the mobs and items of a level run into it (`Scene::ships`).
#[derive(Clone, Debug)]
pub struct Ship {
    pub id: i32,
    pub shape: Arc<Shape>,
    pub pos: [f64; 3],
    pub turn: Quat,
    /// All of its solid blocks are in there.
    room: Aabb,
}

/// A structure whose blocks lean over by more than this (the cosine of it) has no floor of its own
/// to walk on: a drawbridge that is let down.
const LEVEL: f64 = 0.85;

impl Ship {
    pub fn new(id: i32, shape: Arc<Shape>, pos: [f64; 3], turn: Quat) -> Ship {
        let [low, high] = shape.room;
        let middle = turn::turned(turn, std::array::from_fn(|i| (low[i] + high[i]) as f64 / 2.0));
        let sides: [[f64; 3]; 3] =
            std::array::from_fn(|i| turn::turned(turn, std::array::from_fn(|k| if k == i { (high[i] - low[i]) as f64 / 2.0 } else { 0.0 })));
        // (A cube reaches 0.87 blocks from its middle as it turns, and a fence's top is one above its block's.)
        let half: [f64; 3] = std::array::from_fn(|k| sides.iter().map(|s| s[k].abs()).sum::<f64>() + 1.9);
        let room = Aabb { min: std::array::from_fn(|i| pos[i] + middle[i] - half[i]), max: std::array::from_fn(|i| pos[i] + middle[i] + half[i]) };
        Ship { id, shape, pos, turn, room }
    }

    /// The land it is on, by whole cubes of 8 blocks: that is another only now and then as it goes.
    pub fn land(&self) -> Aabb {
        const CUBE: f64 = 8.0;
        Aabb { min: self.room.min.map(|v| (v / CUBE).floor() * CUBE), max: self.room.max.map(|v| (v / CUBE).ceil() * CUBE) }
    }

    /// Whether this is the same one, in the same place.
    pub fn is_as(&self, o: &Ship) -> bool {
        self.id == o.id && Arc::ptr_eq(&self.shape, &o.shape) && self.pos == o.pos && self.turn == o.turn
    }

    /// The boxes of it that reach into `area`.
    pub fn boxes(&self, area: &Aabb, out: &mut Vec<Aabb>) {
        if self.room.intersects(area) {
            Stands { shape: &self.shape, pos: self.pos, turn: self.turn }.each_box(area, |b| out.push(b));
        }
    }

    /// Whether any of it may be that near to a place.
    pub fn reaches(&self, p: [f64; 3], far: f64) -> bool {
        (0..3).all(|i| self.room.min[i] - far <= p[i] && p[i] <= self.room.max[i] + far)
    }

    /// Where a place of the world is for who is on it: the block at `at` goes from there to one more
    /// each way, as blocks do in the world.
    pub fn inside(&self, p: [f64; 3]) -> [f64; 3] {
        turn::turned(turn::undone(self.turn), std::array::from_fn(|i| p[i] - self.pos[i])).map(|v| v + 0.5)
    }

    /// The other way round.
    pub fn outside(&self, p: [f64; 3]) -> [f64; 3] {
        let d = turn::turned(self.turn, p.map(|v| v - 0.5));
        std::array::from_fn(|i| self.pos[i] + d[i])
    }

    /// Which of its places has this place of the world in it.
    pub fn cell(&self, p: [f64; 3]) -> [i32; 3] {
        self.inside(p).map(|v| v.floor() as i32)
    }

    /// Which block of the world has the middle of this place of its own in it.
    pub fn block_at(&self, at: [i32; 3]) -> [i32; 3] {
        self.outside(at.map(|v| v as f64 + 0.5)).map(|v| v.floor() as i32)
    }

    /// Whether its blocks stand upright, more or less.
    pub fn is_level(&self) -> bool {
        turn::turned(self.turn, [0.0, 1.0, 0.0])[1] > LEVEL
    }

    /// How wide somebody is between the walls of it. Everybody's box stands as the world does, not as
    /// the structure, so they need more room on one that stands askew.
    pub fn girth(&self, width: f32) -> f32 {
        let side = turn::turned(self.turn, [1.0, 0.0, 0.0]);
        let more = ((side[0].abs() + side[2].abs()) / side[0].hypot(side[2]).max(0.1)) as f32;
        (width + SLIM as f32) * more - SLIM as f32
    }

    /// Whether somebody with this box stands on it.
    pub fn is_under(&self, b: &Aabb) -> bool {
        const NEAR: f64 = 0.06;
        let area = Aabb { min: [b.min[0], b.min[1] - NEAR, b.min[2]], max: [b.max[0], b.min[1] + NEAR, b.max[2]] };
        let mut on = false;
        if self.room.intersects(&area) {
            Stands { shape: &self.shape, pos: self.pos, turn: self.turn }.each_box(&area, |c| on |= (c.max[1] - b.min[1]).abs() < NEAR);
        }
        on
    }
}

/// A place on a moving structure, which goes along with it: where a plugin sends somebody.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    ship: i32,
    at: [f64; 3],
}

impl Spot {
    /// None: this place of the world is not on the floor of any of them.
    pub fn of(ships: &[Ship], p: [f64; 3]) -> Option<Spot> {
        // (Floors of theirs are seldom as high as blocks, by which plugins may go.)
        let area = Aabb { min: [p[0] - 0.1, p[1] - 0.6, p[2] - 0.1], max: [p[0] + 0.1, p[1] + 0.6, p[2] + 0.1] };
        let mut boxes = Vec::new();
        let ship = ships.iter().find(|s| {
            s.boxes(&area, &mut boxes);
            !boxes.is_empty()
        })?;
        Some(Spot { ship: ship.id, at: ship.inside(p) })
    }

    /// Where a place of the world is for who is on that structure.
    pub fn aboard(&self, ships: &[Ship], p: [f64; 3]) -> Option<[f64; 3]> {
        ships.iter().find(|s| s.id == self.ship).map(|s| s.inside(p))
    }

    /// Where in the world it is now. None: the structure is gone.
    pub fn now(&self, ships: &[Ship]) -> Option<[f64; 3]> {
        ships.iter().find(|s| s.id == self.ship).map(|s| s.outside(self.at))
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

    /// What a mob thought ahead of its turn is worth nothing once a structure near it has gone on.
    #[test]
    fn thoughts_notice_structures_that_move() {
        use crate::game::mob::Scene;
        use crate::game::mob::notes::{self, Notes};
        let shape = Arc::new(Shape::new([([0; 3], state("stone"))].into_iter()));
        let at = |x: f64, turn| vec![Ship::new(7, shape.clone(), [x, 0.5, 0.5], turn)];
        let around = |x: f64| Aabb { min: [x, 0.0, 0.0], max: [x + 1.0, 1.0, 1.0] };
        // (Who is beside it, who is far from it, and who asks about all there are.)
        let hold = |now: Vec<Ship>| {
            let mut scene = Scene::new(Vec::new());
            scene.set_ships(at(0.5, NO_TURN));
            scene.think_ahead();
            let looks: [&dyn Fn(&Scene); 3] = [&|s| _ = s.ships_in(&around(2.0)), &|s| _ = s.ships_in(&around(20.0)), &|s| _ = s.ships()];
            let all = looks.map(|look| {
                let mut n = Notes::default();
                notes::take(&mut n, || look(&scene));
                n
            });
            scene.set_ships(now);
            all.map(|n| scene.holds(&n))
        };
        assert_eq!(hold(at(0.5, NO_TURN)), [true; 3], "it is where it was");
        assert_eq!(hold(at(0.6, NO_TURN)), [false, true, false], "it went on a little");
        assert_eq!(hold(at(0.5, [0.0, 0.1, 0.0, 0.995])), [false, true, false], "it turned");
        assert_eq!(hold(at(20.0, NO_TURN)), [false; 3], "it went to the other");
        assert_eq!(hold(Vec::new()), [false; 3], "it is gone");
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

    /// Askew, mobs run into boxes hardly wider than the blocks are, and through no gap between them.
    #[test]
    fn boxes_are_slim_where_a_structure_stands_askew() {
        let floor = (-3..=3).flat_map(|x| (-3..=3).map(move |z| ([x, 0, z], state("stone"))));
        let shape = Shape::new(floor.chain((-3..=3).map(|z| ([0, 1, z], state("stone")))));
        let boxes = |yaw: f64, area: Aabb| {
            let (mut n, turn) = (0, turn::about([0.0, 1.0, 0.0], yaw).unwrap_or(NO_TURN));
            Stands { shape: &shape, pos: [0.5; 3], turn }.each_box(&area, |b| {
                assert!(b.intersects(&area));
                n += 1;
            });
            n
        };
        for yaw in [0.0, 90.0, 13.0, 45.0, 200.0] {
            let turn = turn::about([0.0, 1.0, 0.0], yaw).unwrap_or(NO_TURN);
            for i in 0..40 {
                let along = i as f64 * 0.1 - 2.0;
                let at = |off: f64| turn::turned(turn, [off, 0.0, along]).map(|v| v + 0.5);
                let feet = |off: f64, down: f64| Aabb::at([at(off)[0], 1.0 - down, at(off)[2]], 0.2, 0.5);
                // An item lies on the floor and falls through nowhere; the wall ends where it is seen to end.
                assert!(boxes(yaw, feet(1.5, 0.1)) > 0, "a hole in the floor at {along} ({yaw})");
                assert!(boxes(yaw, feet(0.0, 0.0)) > 0, "a hole in the wall at {along} ({yaw})");
                assert_eq!(boxes(yaw, feet(0.71, 0.0)), 0, "the wall reaches out at {along} ({yaw})");
            }
        }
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
