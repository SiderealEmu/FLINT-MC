//! `DensityVolume`: a grid of block positions sampled together, x-major then z then y
//! (index = y + (z + x * size_z) * size_y).

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Volume {
    pub size_x: i32,
    pub size_y: i32,
    pub size_z: i32,
    pub min_x: i32,
    pub min_y: i32,
    pub min_z: i32,
    pub step_x: i32,
    pub step_y: i32,
    pub step_z: i32,
}

impl Volume {
    pub fn blocks(size_x: i32, size_y: i32, size_z: i32, min_x: i32, min_y: i32, min_z: i32) -> Self {
        Self::stepped(size_x, size_y, size_z, min_x, min_y, min_z, 1, 1, 1)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn stepped(size_x: i32, size_y: i32, size_z: i32, min_x: i32, min_y: i32, min_z: i32, step_x: i32, step_y: i32, step_z: i32) -> Self {
        debug_assert!(size_x > 0 && size_y > 0 && size_z > 0 && step_x > 0 && step_y > 0 && step_z > 0);
        Self { size_x, size_y, size_z, min_x, min_y, min_z, step_x, step_y, step_z }
    }

    #[inline]
    pub fn size(&self) -> usize {
        (self.size_x * self.size_y * self.size_z) as usize
    }
    #[inline]
    pub fn index(&self, x: i32, y: i32, z: i32) -> usize {
        (y + (z + x * self.size_z) * self.size_y) as usize
    }
    #[inline]
    pub fn block_x(&self, x: i32) -> i32 {
        self.min_x + x * self.step_x
    }
    #[inline]
    pub fn block_y(&self, y: i32) -> i32 {
        self.min_y + y * self.step_y
    }
    #[inline]
    pub fn block_z(&self, z: i32) -> i32 {
        self.min_z + z * self.step_z
    }
    pub fn max_x(&self) -> i32 {
        self.block_x(self.size_x - 1)
    }
    pub fn max_y(&self) -> i32 {
        self.block_y(self.size_y - 1)
    }
    pub fn max_z(&self) -> i32 {
        self.block_z(self.size_z - 1)
    }
    pub fn stride_x(&self) -> usize {
        (self.size_z * self.size_y) as usize
    }
    pub fn stride_z(&self) -> usize {
        self.size_y as usize
    }

    pub fn fits_on_grid(&self, sx: i32, sy: i32, sz: i32) -> bool {
        (self.size_x == 1 || self.step_x % sx == 0)
            && (self.size_y == 1 || self.step_y % sy == 0)
            && (self.size_z == 1 || self.step_z % sz == 0)
            && self.min_x.rem_euclid(sx) == 0
            && self.min_y.rem_euclid(sy) == 0
            && self.min_z.rem_euclid(sz) == 0
    }

    /// Index of a block in this volume, if it is one of its sample points.
    #[inline]
    pub fn index_of_block(&self, bx: i32, by: i32, bz: i32) -> Option<usize> {
        let (rx, ry, rz) = (bx - self.min_x, by - self.min_y, bz - self.min_z);
        if self.step_x == 1 && self.step_y == 1 && self.step_z == 1 {
            if rx >= 0 && ry >= 0 && rz >= 0 && rx < self.size_x && ry < self.size_y && rz < self.size_z {
                return Some(self.index(rx, ry, rz));
            }
        } else if rx >= 0
            && ry >= 0
            && rz >= 0
            && rx < self.size_x * self.step_x
            && ry < self.size_y * self.step_y
            && rz < self.size_z * self.step_z
            && rx.rem_euclid(self.step_x) == 0
            && ry.rem_euclid(self.step_y) == 0
            && rz.rem_euclid(self.step_z) == 0
        {
            return Some(self.index(rx.div_euclid(self.step_x), ry.div_euclid(self.step_y), rz.div_euclid(self.step_z)));
        }
        None
    }
}
