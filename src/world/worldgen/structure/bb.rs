//! `BoundingBox`: an inclusive box of blocks.

use crate::world::worldgen::feature::level::{Dir, P};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BoundingBox {
    pub min_x: i32,
    pub min_y: i32,
    pub min_z: i32,
    pub max_x: i32,
    pub max_y: i32,
    pub max_z: i32,
}

impl BoundingBox {
    /// The box between two corners (inverted bounds are swapped, as vanilla does).
    pub fn new(min_x: i32, min_y: i32, min_z: i32, max_x: i32, max_y: i32, max_z: i32) -> Self {
        if max_x < min_x || max_y < min_y || max_z < min_z {
            return BoundingBox {
                min_x: min_x.min(max_x),
                min_y: min_y.min(max_y),
                min_z: min_z.min(max_z),
                max_x: min_x.max(max_x),
                max_y: min_y.max(max_y),
                max_z: min_z.max(max_z),
            };
        }
        BoundingBox { min_x, min_y, min_z, max_x, max_y, max_z }
    }

    pub fn at(p: P) -> Self {
        Self::new(p.x, p.y, p.z, p.x, p.y, p.z)
    }

    pub fn from_corners(a: P, b: P) -> Self {
        Self::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z), a.x.max(b.x), a.y.max(b.y), a.z.max(b.z))
    }

    pub fn infinite() -> Self {
        BoundingBox { min_x: i32::MIN, min_y: i32::MIN, min_z: i32::MIN, max_x: i32::MAX, max_y: i32::MAX, max_z: i32::MAX }
    }

    /// `BoundingBox.orientBox`.
    #[allow(clippy::too_many_arguments)]
    pub fn orient(fx: i32, fy: i32, fz: i32, ox: i32, oy: i32, oz: i32, width: i32, height: i32, depth: i32, d: Dir) -> Self {
        match d {
            Dir::North => Self::new(fx + ox, fy + oy, fz - depth + 1 + oz, fx + width - 1 + ox, fy + height - 1 + oy, fz + oz),
            Dir::West => Self::new(fx - depth + 1 + oz, fy + oy, fz + ox, fx + oz, fy + height - 1 + oy, fz + width - 1 + ox),
            Dir::East => Self::new(fx + oz, fy + oy, fz + ox, fx + depth - 1 + oz, fy + height - 1 + oy, fz + width - 1 + ox),
            _ => Self::new(fx + ox, fy + oy, fz + oz, fx + width - 1 + ox, fy + height - 1 + oy, fz + depth - 1 + oz),
        }
    }

    /// The chunk's column of blocks over the whole world height.
    pub fn chunk(cx: i32, cz: i32, min_y: i32, max_y: i32) -> Self {
        Self::new(cx * 16, min_y, cz * 16, cx * 16 + 15, max_y, cz * 16 + 15)
    }

    pub fn intersects(&self, o: &BoundingBox) -> bool {
        self.max_x >= o.min_x && self.min_x <= o.max_x && self.max_z >= o.min_z && self.min_z <= o.max_z && self.max_y >= o.min_y && self.min_y <= o.max_y
    }

    pub fn intersects_xz(&self, min_x: i32, min_z: i32, max_x: i32, max_z: i32) -> bool {
        self.max_x >= min_x && self.min_x <= max_x && self.max_z >= min_z && self.min_z <= max_z
    }

    pub fn encapsulate(&mut self, o: &BoundingBox) {
        self.min_x = self.min_x.min(o.min_x);
        self.min_y = self.min_y.min(o.min_y);
        self.min_z = self.min_z.min(o.min_z);
        self.max_x = self.max_x.max(o.max_x);
        self.max_y = self.max_y.max(o.max_y);
        self.max_z = self.max_z.max(o.max_z);
    }

    pub fn encapsulate_pos(&mut self, p: P) {
        self.encapsulate(&Self::at(p));
    }

    pub fn encapsulating(boxes: impl IntoIterator<Item = BoundingBox>) -> Option<BoundingBox> {
        let mut it = boxes.into_iter();
        let mut r = it.next()?;
        for b in it {
            r.encapsulate(&b);
        }
        Some(r)
    }

    pub fn move_by(&mut self, dx: i32, dy: i32, dz: i32) {
        self.min_x += dx;
        self.min_y += dy;
        self.min_z += dz;
        self.max_x += dx;
        self.max_y += dy;
        self.max_z += dz;
    }

    pub fn moved(&self, dx: i32, dy: i32, dz: i32) -> Self {
        let mut b = *self;
        b.move_by(dx, dy, dz);
        b
    }

    pub fn inflated(&self, x: i32, y: i32, z: i32) -> Self {
        Self::new(self.min_x - x, self.min_y - y, self.min_z - z, self.max_x + x, self.max_y + y, self.max_z + z)
    }

    #[inline]
    pub fn is_inside(&self, p: P) -> bool {
        p.x >= self.min_x && p.x <= self.max_x && p.z >= self.min_z && p.z <= self.max_z && p.y >= self.min_y && p.y <= self.max_y
    }

    pub fn x_span(&self) -> i32 {
        self.max_x - self.min_x + 1
    }
    pub fn y_span(&self) -> i32 {
        self.max_y - self.min_y + 1
    }
    pub fn z_span(&self) -> i32 {
        self.max_z - self.min_z + 1
    }

    pub fn center(&self) -> P {
        P::new(self.min_x + (self.max_x - self.min_x + 1) / 2, self.min_y + (self.max_y - self.min_y + 1) / 2, self.min_z + (self.max_z - self.min_z + 1) / 2)
    }

    /// The saved form (`BB`: int array of the six bounds).
    pub fn to_ints(&self) -> Vec<i32> {
        vec![self.min_x, self.min_y, self.min_z, self.max_x, self.max_y, self.max_z]
    }

    pub fn from_ints(v: &[i32]) -> Option<Self> {
        (v.len() == 6).then(|| Self::new(v[0], v[1], v[2], v[3], v[4], v[5]))
    }
}
