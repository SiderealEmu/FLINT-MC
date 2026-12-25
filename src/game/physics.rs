//! Block collision for entities (vanilla `Entity.move` without step-up), using the
//! collision shapes extracted from the vanilla server.

use super::collide::{self, Who};
use super::mob::view;
use crate::world::World;

/// The whole number below or above, as blocks need it all the time: what `floor() as i32` and `ceil()
/// as i32` give, but without a call for each (processors have an instruction for it, but not all that
/// Flint runs on).
pub trait Whole {
    fn below(self) -> i32;
    fn above(self) -> i32;
}

impl Whole for f64 {
    #[inline(always)]
    fn below(self) -> i32 {
        let near = self as i32;
        near.saturating_sub((self < near as f64) as i32)
    }
    #[inline(always)]
    fn above(self) -> i32 {
        let near = self as i32;
        near.saturating_add((self > near as f64) as i32)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Aabb {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Aabb {
    /// A box of `width`×`height` standing at `pos` (feet centre).
    pub fn at(pos: [f64; 3], width: f64, height: f64) -> Aabb {
        let h = width / 2.0;
        Aabb { min: [pos[0] - h, pos[1], pos[2] - h], max: [pos[0] + h, pos[1] + height, pos[2] + h] }
    }
    pub fn inflate(&self, x: f64, y: f64, z: f64) -> Aabb {
        Aabb { min: [self.min[0] - x, self.min[1] - y, self.min[2] - z], max: [self.max[0] + x, self.max[1] + y, self.max[2] + z] }
    }
    pub fn intersects(&self, o: &Aabb) -> bool {
        (0..3).all(|a| self.min[a] < o.max[a] && self.max[a] > o.min[a])
    }
    /// `Shapes.joinIsNotEmpty` for two boxes: they overlap by more than rounding.
    pub fn reaches_into(&self, o: &Aabb) -> bool {
        (0..3).all(|a| self.min[a] + 1.0e-7 < o.max[a] && self.max[a] - 1.0e-7 > o.min[a])
    }
    pub fn offset(&self, d: [f64; 3]) -> Aabb {
        Aabb { min: [self.min[0] + d[0], self.min[1] + d[1], self.min[2] + d[2]], max: [self.max[0] + d[0], self.max[1] + d[1], self.max[2] + d[2]] }
    }
    /// Expand towards a movement (the swept box).
    fn expand_towards(&self, d: [f64; 3]) -> Aabb {
        let mut b = *self;
        for a in 0..3 {
            if d[a] < 0.0 { b.min[a] += d[a] } else { b.max[a] += d[a] }
        }
        b
    }
}

/// Collision boxes of the blocks a box touches, in world coordinates, for nobody in
/// particular.
pub fn block_boxes(world: &World, area: &Aabb) -> Vec<Aabb> {
    block_boxes_for(world, &Who::NONE, area)
}

/// Collision boxes `who` meets of the blocks a box touches.
pub fn block_boxes_for(world: &World, who: &Who, area: &Aabb) -> Vec<Aabb> {
    let mut out = Vec::new();
    let (x0, x1) = (area.min[0].below(), area.max[0].above());
    let (y0, y1) = ((area.min[1].below()).saturating_sub(1), area.max[1].above());
    let (z0, z1) = (area.min[2].below(), area.max[2].above());
    if view::is_vast([x0, y0, z0], [x1, y1, z1]) {
        view::block_boxes_for(&view::Region::new(world), who, area, &mut out);
        return out;
    }
    for x in x0..x1 {
        for z in z0..z1 {
            for y in y0..y1 {
                for b in collide::boxes(world.get_block(x, y, z), [x, y, z], who) {
                    let bb = Aabb {
                        min: [x as f64 + b[0] as f64, y as f64 + b[1] as f64, z as f64 + b[2] as f64],
                        max: [x as f64 + b[3] as f64, y as f64 + b[4] as f64, z as f64 + b[5] as f64],
                    };
                    if bb.intersects(area) {
                        out.push(bb);
                    }
                }
            }
        }
    }
    world.each_lid(|min, max| out.extend(Some(Aabb { min, max }).filter(|b| b.intersects(area))));
    world.moved_near(area.min, area.max, |_, min, max| out.extend(Some(Aabb { min, max }).filter(|b| b.intersects(area))));
    out
}

/// How far `b` can move along `axis` by `d` before hitting `o` (vanilla `Shapes.collide`).
fn clip(axis: usize, b: &Aabb, o: &Aabb, d: f64) -> f64 {
    let (a1, a2) = ((axis + 1) % 3, (axis + 2) % 3);
    if !(b.max[a1] > o.min[a1] && b.min[a1] < o.max[a1] && b.max[a2] > o.min[a2] && b.min[a2] < o.max[a2]) {
        return d;
    }
    const EPS: f64 = 1e-7;
    if d > 0.0 && o.min[axis] >= b.max[axis] - EPS {
        d.min(o.min[axis] - b.max[axis])
    } else if d < 0.0 && o.max[axis] <= b.min[axis] + EPS {
        d.max(o.max[axis] - b.min[axis])
    } else {
        d
    }
}

/// `EntityType.getYOffset`: how high something `width` by `height` that comes out of an item
/// stands in the block `pos`: on what is in this block (with `below` also on what is in the one
/// under it), whatever reaches in from the blocks around.
pub fn settled_y(world: &World, pos: [i32; 3], width: f64, height: f64, below: bool) -> f64 {
    let [x, y, z] = pos.map(f64::from);
    let drop = if below { -2.0 } else { -1.0 };
    let start = Aabb::at([x + 0.5, y + 1.0, z + 0.5], width, height);
    let area = Aabb { min: [x, y + 1.0 + drop, z], max: [x + 1.0, y + 1.0, z + 1.0] };
    y + 1.0 + block_boxes(world, &area).iter().fold(drop, |d, o| clip(1, &start, o, d))
}

pub struct Moved {
    pub delta: [f64; 3],
    pub on_ground: bool,
    pub hit: [bool; 3],
}

/// Move a box through the world, stopping at blocks. Y first, then the larger horizontal axis.
pub fn move_box(world: &World, b: &Aabb, d: [f64; 3]) -> Moved {
    move_box_for(world, &Who::NONE, b, d)
}

/// `move_box` for an entity some blocks treat in their own way, and that the world border
/// stops.
pub fn move_box_for(world: &World, who: &Who, b: &Aabb, d: [f64; 3]) -> Moved {
    let area = b.expand_towards(d);
    let mut boxes = block_boxes_for(world, who, &area);
    boxes.extend(who.walls(world.border(), &area));
    let mut cur = *b;
    let mut out = [0.0; 3];
    let order = if d[0].abs() < d[2].abs() { [1, 2, 0] } else { [1, 0, 2] };
    for axis in order {
        let mut m = d[axis];
        if m == 0.0 {
            continue;
        }
        for o in &boxes {
            m = clip(axis, &cur, o, m);
        }
        let mut step = [0.0; 3];
        step[axis] = m;
        cur = cur.offset(step);
        out[axis] = m;
    }
    let hit = [out[0] != d[0], out[1] != d[1], out[2] != d[2]];
    Moved { delta: out, on_ground: hit[1] && d[1] < 0.0, hit }
}


#[cfg(test)]
mod tests {
    use super::Whole;

    #[test]
    fn whole_numbers_are_those_of_floor_and_ceil() {
        let mut rng = fastrand::Rng::with_seed(5);
        let edges = [0.0, -0.0, 0.5, 1.0, 2147483646.5, 2147483647.0, 2147483647.5, 2147483648.0, 2147483649.5, 1e300, 5e-324, f64::INFINITY, f64::NAN];
        let drawn: Vec<f64> = (0..200_000).map(|i| if i % 2 == 0 { (rng.f64() - 0.5) * 6e7 } else { f64::from_bits(rng.u64(..)) }).collect();
        for v in edges.into_iter().flat_map(|v| [v, -v]).chain(drawn) {
            assert_eq!((v.below(), v.above()), (v.floor() as i32, v.ceil() as i32), "{v}");
        }
    }
}
