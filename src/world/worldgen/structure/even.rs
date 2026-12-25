//! Flint's own `flint:even_ground` of a jigsaw structure: a village on hills whose streets climb
//! gently, with stairs where they go up, and with the ground made to fit them and the houses.
//!
//! Vanilla lays its streets over the land as it is, however steep, and puts each house as high as the
//! land is at its door. Here every street gets heights of its own as the village is planned: they follow
//! the land, smoothed, but never climb faster than `max_slope`. Houses stand as high as their street.
//! Then the ground is raised or cut to those heights as the chunk is made, and around them it runs out
//! into the land there is. Where the land falls away nothing is filled in: houses stand on posts there
//! and streets become bridges. Where that would change the land by more than `max_change` blocks nothing is
//! built, so a village goes round a mountain and not up on it.

use super::bb::BoundingBox;
use super::piece::Rotation;
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::feature::level::*;
use serde_json::Value;

/// How far from its streets and houses the ground may be changed. (What a structure that shapes the
/// land may reach beyond its box.)
const REACH: i32 = 12;
/// So many blocks of ground are put under a house or street at the most.
const FILL: i32 = 2;
/// How much of a rock on a street is taken away.
const ROOM: i32 = 16;
/// How long posts may be.
const POST: i32 = 14;

#[derive(Clone, Debug, PartialEq)]
pub struct EvenGround {
    /// How many blocks a street may climb in one.
    pub max_slope: f32,
    /// How many blocks the land may be raised or cut for a street or house.
    pub max_change: i32,
    /// The stairs where a street climbs.
    stairs: Option<u16>,
    /// What a street is made of over water.
    bridge: Option<u16>,
    /// What houses and bridges stand on where the land falls away.
    posts: Option<u16>,
}

impl EvenGround {
    pub fn of(structure: &Value) -> Option<EvenGround> {
        Self::parse(structure.get("flint:even_ground")?).ok()
    }

    pub fn parse(v: &Value) -> Result<EvenGround, String> {
        const KEY: &str = "flint:even_ground";
        let num = |k: &str, lo: f64, hi: f64| {
            let n = v.get(k).ok_or_else(|| format!("{KEY} without {k}"))?;
            n.as_f64().filter(|n| (lo..=hi).contains(n)).ok_or_else(|| format!("{k} of {KEY} is not a number from {lo} to {hi}"))
        };
        let block = |k: &str| {
            let Some(b) = v.get(k) else { return Ok(None) };
            let name = b.as_str().ok_or_else(|| format!("{k} of {KEY} has to name a block"))?;
            let state = crate::data::blocks::registry().state(name.strip_prefix("minecraft:").unwrap_or(name), |_| None);
            state.map(Some).ok_or_else(|| format!("unknown block {name} as {k} of {KEY}"))
        };
        let stairs = block("stairs")?;
        if stairs.is_some_and(|s| !has_prop(s, "facing") || !has_prop(s, "half")) {
            return Err(format!("stairs of {KEY} are no stairs"));
        }
        Ok(EvenGround { max_slope: num("max_slope", 0.05, 1.0)? as f32, max_change: num("max_change", 0.0, 64.0)? as i32, stairs, bridge: block("bridge")?, posts: block("posts")? })
    }
}

/// How high a street lies: at its middle and at each of its ends (the first free layer over it).
#[derive(Clone, Debug, PartialEq)]
pub struct Street {
    mid: (i32, i32),
    mid_level: f32,
    /// How far its middle, where streets cross, is level to each side.
    flat: i32,
    ends: Vec<End>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct End {
    x: i32,
    z: i32,
    /// Which way the street leaves there.
    out: Dir,
    level: f32,
}

impl Street {
    /// A street that starts at the height `level` at the first of `ends` (where they are, and which
    /// way they lead). It is `half` blocks wide to each side of its middle line. `land` tells how high
    /// the land is at a place.
    pub fn over(even: &EvenGround, ends: &[(P, Dir)], half: i32, level: f32, mut land: impl FnMut(i32, i32) -> f32) -> Street {
        let (from, _) = ends[0];
        // Where the ways from its ends meet.
        let mean = |along_x: bool| {
            // (An end that leads along z tells the x of its way, and one along x the z.)
            let of = |lateral: bool| -> Vec<i32> {
                ends.iter().filter(|(_, d)| ((d.step().0 != 0) == along_x) != lateral).map(|(p, _)| if along_x { p.x } else { p.z }).collect()
            };
            let some = Some(of(true)).filter(|v| !v.is_empty()).unwrap_or_else(|| of(false));
            some.iter().sum::<i32>().div_euclid(some.len() as i32)
        };
        let mid = (mean(true), mean(false));
        let crosses = ends.iter().any(|(_, d)| d.axis() != ends[0].1.axis());
        let flat = if crosses { half } else { 0 };
        let far = |x: i32, z: i32| ((x - mid.0).abs().max((z - mid.1).abs()) - flat).max(0) as f32;
        let mut climb = |from: f32, x: i32, z: i32, way: f32| land(x, z).clamp(from - way * even.max_slope, from + way * even.max_slope);
        let mid_level = climb(level, mid.0, mid.1, far(from.x, from.z));
        let levels = ends.iter().enumerate().map(|(i, &(p, out))| {
            let level = if i == 0 { level } else { climb(mid_level, p.x, p.z, far(p.x, p.z)) };
            End { x: p.x, z: p.z, out, level }
        });
        Street { mid, mid_level, flat, ends: levels.collect() }
    }

    /// How high it lies at a block. It is level from side to side.
    pub fn level(&self, x: i32, z: i32) -> f32 {
        self.arm(x, z).1
    }

    /// Which way the arm of the street leads that a block is on, and how high it is there.
    fn arm(&self, x: i32, z: i32) -> (Dir, f32) {
        let (dx, dz) = (x - self.mid.0, z - self.mid.1);
        let along = |e: &End| {
            let (sx, _, sz) = e.out.step();
            dx * sx + dz * sz
        };
        let Some(e) = self.ends.iter().max_by_key(|e| along(e)) else { return (Dir::North, self.mid_level) };
        let (sx, _, sz) = e.out.step();
        let long = ((e.x - self.mid.0) * sx + (e.z - self.mid.1) * sz - self.flat).max(1) as f32;
        (e.out, self.mid_level + (e.level - self.mid_level) * ((along(e) - self.flat) as f32 / long).clamp(0.0, 1.0))
    }

    pub fn goes_on(&self) -> bool {
        self.ends.len() > 1
    }

    /// The heights to look at whether the land is fit for it.
    pub fn levels(&self) -> impl Iterator<Item = (i32, i32, f32)> + '_ {
        self.ends.iter().skip(1).map(|e| (e.x, e.z, e.level)).chain([(self.mid.0, self.mid.1, self.mid_level)])
    }

    /// The lowest and the highest layer of it.
    pub fn span(&self) -> (i32, i32) {
        let all = self.ends.iter().map(|e| e.level).chain([self.mid_level]);
        let (lo, hi) = all.fold((f32::MAX, f32::MIN), |(lo, hi), l| (lo.min(l), hi.max(l)));
        (lo.round() as i32, hi.round() as i32)
    }

    pub fn tag(&self) -> Tag {
        let mut c = Compound::new();
        c.insert("x", Tag::Int(self.mid.0));
        c.insert("z", Tag::Int(self.mid.1));
        c.insert("level", Tag::Float(self.mid_level));
        c.insert("flat", Tag::Int(self.flat));
        let ends = self.ends.iter().map(|e| {
            let mut c = Compound::new();
            c.insert("x", Tag::Int(e.x));
            c.insert("z", Tag::Int(e.z));
            c.insert("out", Tag::String(e.out.name().to_string()));
            c.insert("level", Tag::Float(e.level));
            Tag::Compound(c)
        });
        c.insert("ends", Tag::List(10, ends.collect()));
        Tag::Compound(c)
    }

    pub fn read(c: &Compound) -> Option<Street> {
        let int = |c: &Compound, k: &str| c.int(k).map(|n| n as i32);
        let level = |c: &Compound| c.float("level").map(|n| n as f32);
        let ends = c.list("ends")?.iter().map(|t| {
            let Tag::Compound(e) = t else { return None };
            Some(End { x: int(e, "x")?, z: int(e, "z")?, out: Dir::from_name(e.str("out")?)?, level: level(e)? })
        });
        Some(Street { mid: (int(c, "x")?, int(c, "z")?), mid_level: level(c)?, flat: int(c, "flat")?, ends: ends.collect::<Option<_>>()? })
    }

    /// Put stairs where it climbs and planks where it goes over water, once its blocks are laid.
    pub fn finish(&self, w: &mut Region, even: &EvenGround, cells: &[(i32, i32)], within: &BoundingBox) {
        if w.shift != 0 {
            return;
        }
        for &(x, z) in cells {
            let (out, level) = self.arm(x, z);
            let y = level.round() as i32;
            let p = P::new(x, y - 1, z);
            if !within.is_inside(p) || is_air(w.get(p)) || liquid(w.get(p)) {
                continue;
            }
            // (Boulders and the like are there before the village.)
            let rock = (0..ROOM).take_while(|&n| facts().collision_full_block(w.get(p.above_n(n + 1)))).count() as i32;
            for n in 0..rock {
                w.set(p.above_n(n + 1), crate::world::worldgen::aquifer::AIR, 2);
            }
            let lower = |d: Dir| {
                let (sx, _, sz) = d.step();
                cells.contains(&(x + sx, z + sz)) && (self.level(x + sx, z + sz).round() as i32) < y
            };
            let sides = [out, out.opposite(), out.clockwise(), out.counter_clockwise()];
            let down = sides.into_iter().find(|d| lower(*d)).filter(|d| !lower(d.opposite()));
            let under = w.get(p.below());
            if open(under) && x.rem_euclid(3) == 0 && z.rem_euclid(3) == 0 {
                post(w, even, p.below());
            }
            if let (Some(stairs), Some(down), true) = (even.stairs, down, is_air(w.get(p.above()))) {
                w.set(p, with_prop(stairs, "facing", down.opposite().name()), 2);
            } else if let (Some(bridge), true) = (even.bridge, open(under)) {
                w.set(p, bridge, 2);
            }
        }
    }
}

/// Whether a block carries nothing.
fn open(state: u16) -> bool {
    is_air(state) || liquid(state) || replaceable(state)
}

/// A post from a place down to the ground.
fn post(w: &mut Region, even: &EvenGround, top: P) {
    let Some(state) = even.posts else { return };
    let long = (0..POST + FILL).take_while(|&n| top.y - n > w.min_y && open(w.get(top.below_n(n)))).count() as i32;
    for n in 0..long {
        w.set(top.below_n(n), state, 2);
    }
}

/// Put a house on posts where there is no ground under it. `level`: the first layer over its floor.
pub fn stand(w: &mut Region, even: &EvenGround, b: &BoundingBox, level: i32, within: &BoundingBox) {
    if w.shift != 0 {
        return;
    }
    // At the corners, and every few blocks between them.
    let stands = |c: i32, lo: i32, hi: i32| {
        let n = ((hi - lo + 4) / 5).max(1);
        (0..=n).any(|i| c == lo + (hi - lo) * i / n)
    };
    for z in b.min_z.max(within.min_z)..=b.max_z.min(within.max_z) {
        for x in b.min_x.max(within.min_x)..=b.max_x.min(within.max_x) {
            let floor = P::new(x, level - 1, z);
            if open(w.get(floor)) || !open(w.get(floor.below())) {
                continue;
            }
            if stands(x, b.min_x, b.max_x) && stands(z, b.min_z, b.max_z) {
                post(w, even, floor.below());
            } else if let Some(planks) = even.bridge {
                w.set(floor.below(), planks, 2);
            }
        }
    }
}

/// Where the blocks are that a street lies on (the lowest layer of its template).
pub fn cells(template: &super::template::Template, pos: P, r: Rotation) -> Vec<(i32, i32)> {
    let Some(blocks) = template.palettes.first() else { return Vec::new() };
    let low = blocks.iter().filter(|b| b.pos.y == 0 && !is_air(b.state));
    low.map(|b| super::template::transform(b.pos, super::piece::Mirror::None, r, P::new(0, 0, 0)).add(pos)).map(|p| (p.x, p.z)).collect()
}

#[derive(Clone, Copy)]
struct Cell {
    level: i32,
    street: bool,
}

/// What the ground has to be like in a square of columns.
pub struct Ground {
    x0: i32,
    z0: i32,
    wide: i32,
    cells: Vec<Option<Cell>>,
}

/// What is planned near a column.
#[derive(Clone, Copy, Debug)]
struct Near {
    level: f32,
    away: f32,
    street: bool,
}

/// How a column changes. Layers count from the bottom of the noise.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    /// The first free layer over the ground, now and then.
    pub was: i32,
    pub becomes: i32,
    /// A single layer over water or a dip carries a street here, and the ground stays.
    pub bridge: bool,
    /// Something stands here, so no cave opens right below.
    pub firm: bool,
}

impl Ground {
    /// For the `side` by `side` columns from `x0`, `z0`.
    pub fn new(x0: i32, z0: i32, side: i32) -> Ground {
        let wide = side + 2 * REACH;
        Ground { x0: x0 - REACH, z0: z0 - REACH, wide, cells: vec![None; (wide * wide) as usize] }
    }

    fn put(&mut self, x: i32, z: i32, cell: Cell) {
        let (i, j) = (x - self.x0, z - self.z0);
        if (0..self.wide).contains(&i) && (0..self.wide).contains(&j) {
            self.cells[(j * self.wide + i) as usize] = Some(cell);
        }
    }

    pub fn house(&mut self, b: &BoundingBox, level: i32) {
        for z in b.min_z.max(self.z0)..=b.max_z.min(self.z0 + self.wide - 1) {
            for x in b.min_x.max(self.x0)..=b.max_x.min(self.x0 + self.wide - 1) {
                self.put(x, z, Cell { level, street: false });
            }
        }
    }

    pub fn street(&mut self, s: &Street, cells: &[(i32, i32)]) {
        for &(x, z) in cells {
            self.put(x, z, Cell { level: s.level(x, z).round() as i32, street: true });
        }
    }

    pub fn is_empty(&self) -> bool {
        self.cells.iter().all(|c| c.is_none())
    }

    fn near(&self, x: i32, z: i32) -> Option<Near> {
        let (i, j) = (x - self.x0, z - self.z0);
        let at = |i: i32, j: i32| if (0..self.wide).contains(&i) && (0..self.wide).contains(&j) { self.cells[(j * self.wide + i) as usize] } else { None };
        if let Some(c) = at(i, j) {
            return Some(Near { level: c.level as f32, away: 0.0, street: c.street });
        }
        let (mut sum, mut weights, mut nearest) = (0.0, 0.0, (i32::MAX, false));
        for dj in -REACH..=REACH {
            for di in -REACH..=REACH {
                let d2 = di * di + dj * dj;
                if d2 > REACH * REACH {
                    continue;
                }
                if let Some(c) = at(i + di, j + dj) {
                    let w = 1.0 / (d2 * d2) as f32;
                    sum += w * c.level as f32;
                    weights += w;
                    if d2 < nearest.0 {
                        nearest = (d2, c.street);
                    }
                }
            }
        }
        (weights > 0.0).then(|| Near { level: sum / weights, away: (nearest.0 as f32).sqrt(), street: nearest.1 })
    }

    /// What becomes of a column whose ground ends below the layer `ground` and its water below
    /// `water` (the same, where there is none). `sea`: the first layer over the sea. All count from
    /// the layer `bottom`.
    pub fn change(&self, x: i32, z: i32, ground: i32, water: i32, sea: i32, bottom: i32) -> Option<Change> {
        let n = self.near(x, z)?;
        let level = n.level - bottom as f32;
        let firm = n.away < 1.5;
        if water > ground && n.street {
            // It crosses on planks: at its own height, or right on the water.
            let level = level.round() as i32;
            return (n.away == 0.0 && level > water).then_some(Change { was: ground, becomes: level, bridge: true, firm: false });
        }
        let drop = (level - ground as f32).round() as i32;
        if n.street && n.away == 0.0 && drop > 2 * FILL {
            return Some(Change { was: ground, becomes: ground + drop, bridge: true, firm: false });
        }
        // Where the land falls away less and less is filled in, and then nothing.
        if drop > FILL && !(n.street && n.away == 0.0) {
            let becomes = (ground + 2 * FILL - drop).max(ground);
            let near = n.away <= FILL as f32;
            return (near && becomes > ground && water == ground).then_some(Change { was: ground, becomes, bridge: false, firm: false });
        }
        // The more there is to even out, the further away it ends.
        let reach = ((level - ground as f32).abs() * 1.7 + 2.0).clamp(3.0, REACH as f32);
        let t = ((n.away - 1.0) / (reach - 1.0)).clamp(0.0, 1.0);
        let land = t * t * (3.0 - 2.0 * t);
        let mut becomes = (level + (ground as f32 - level) * land).round() as i32;
        // Nothing is dug so deep that the sea comes in.
        becomes = becomes.max(ground.min(sea)).max(1);
        if water > ground && becomes < ground {
            becomes = ground;
        }
        (becomes != ground || firm).then_some(Change { was: ground, becomes, bridge: false, firm })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn even() -> EvenGround {
        EvenGround::parse(&serde_json::json!({"max_slope": 0.25, "max_change": 6, "stairs": "minecraft:oak_stairs"})).unwrap()
    }

    #[test]
    fn a_street_climbs_no_faster_than_it_may() {
        // Land like a wall, and a street of 25 blocks towards it.
        let land = |_: i32, z: i32| if z < 10 { 70.0 } else { 100.0 };
        let s = Street::over(&even(), &[(P::new(5, 0, 0), Dir::North), (P::new(5, 0, 24), Dir::South)], 1, 70.0, land);
        let levels: Vec<i32> = (0..25).map(|z| s.level(5, z).round() as i32).collect();
        assert_eq!((levels[0], levels[24]), (70, 76));
        assert!(levels.windows(2).all(|w| (0..=1).contains(&(w[1] - w[0]))), "{levels:?}");
        assert_eq!(s.level(4, 17), s.level(6, 17));
        let Tag::Compound(saved) = s.tag() else { panic!() };
        assert_eq!(Street::read(&saved), Some(s));
    }

    #[test]
    fn crossings_have_an_arm_to_each_side() {
        let ends = [(P::new(0, 0, 0), Dir::North), (P::new(-6, 0, 6), Dir::West), (P::new(6, 0, 6), Dir::East)];
        let s = Street::over(&even(), &ends, 1, 70.0, |x, _| 70.0 + x as f32);
        assert_eq!(s.mid, (0, 6));
        assert_eq!((s.level(0, 0), s.level(0, 6), s.level(-6, 6), s.level(6, 6)), (70.0, 70.0, 68.75, 71.25));
        assert_eq!((s.level(1, 5), s.level(-1, 7)), (70.0, 70.0));
    }

    #[test]
    fn the_ground_runs_out_into_the_land() {
        let mut g = Ground::new(0, 0, 16);
        g.house(&BoundingBox::new(-20, 70, 0, 2, 80, 15), 70);
        let at = |x: i32, ground: i32| g.change(x, 8, ground, ground, 63, 0).map_or(ground, |c| c.becomes);
        assert_eq!((at(0, 68), at(0, 76)), (70, 70));
        let up: Vec<i32> = (3..16).map(|x| at(x, 76)).collect();
        assert_eq!((up[0], up[12]), (70, 76));
        assert!(up.windows(2).all(|w| (0..=2).contains(&(w[1] - w[0]))), "{up:?}");
        // Where it falls away the house stands on posts.
        assert_eq!((at(0, 67), at(0, 66), at(0, 50), at(3, 60)), (68, 66, 50, 60));
        // Deep water beside a street stays.
        let mut g = Ground::new(0, 0, 16);
        let s = Street::over(&even(), &[(P::new(5, 0, 0), Dir::North), (P::new(5, 0, 24), Dir::South)], 1, 65.0, |_, _| 65.0);
        g.street(&s, &[(5, 5)]);
        assert_eq!(g.change(5, 5, 50, 63, 63, 0), Some(Change { was: 50, becomes: 65, bridge: true, firm: false }));
        assert_eq!(g.change(7, 5, 50, 63, 63, 0), None);
    }

    #[test]
    fn wrong_ones_are_refused() {
        for v in [r#"{"max_slope": 0.3}"#, r#"{"max_slope": 3, "max_change": 6}"#, r#"{"max_slope": 0.3, "max_change": 6, "stairs": "minecraft:stone"}"#] {
            assert!(EvenGround::parse(&serde_json::from_str(v).unwrap()).is_err(), "{v}");
        }
    }
}
