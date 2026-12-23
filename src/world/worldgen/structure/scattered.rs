//! Single-piece structures drawn block by block: desert pyramids, jungle temples, swamp
//! huts and buried treasure (`DesertPyramidPiece`, `JungleTemplePiece`, `SwampHutPiece`,
//! `BuriedTreasurePieces`).

use super::piece::{PieceBase, bs, create_chest};
use super::{BoundingBox, Gc, Piece, Start};
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::feature::level::{Dir, Hm, P, Region, is_air, with_prop};
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::terrain::Generator;

/// `ScatteredFeaturePiece`.
#[derive(Clone, Debug)]
pub struct Scattered {
    pub b: PieceBase,
    pub width: i32,
    pub height: i32,
    pub depth: i32,
    pub hpos: i32,
}

impl Scattered {
    fn new(ty: &'static str, west: i32, floor: i32, north: i32, width: i32, height: i32, depth: i32, d: Dir) -> Self {
        let mut b = PieceBase::new(ty, 0, PieceBase::make_bb(west, floor, north, d, width, height, depth));
        b.set_orientation(Some(d));
        Scattered { b, width, height, depth, hpos: -1 }
    }

    fn save(&self, t: &mut Compound) {
        t.insert("Width", Tag::Int(self.width));
        t.insert("Height", Tag::Int(self.height));
        t.insert("Depth", Tag::Int(self.depth));
        t.insert("HPos", Tag::Int(self.hpos));
    }

    fn read(ty: &'static str, c: &Compound) -> Option<Self> {
        let at = |k: &str| c.int(k).unwrap_or(0) as i32;
        let b = PieceBase::read(ty, c)?;
        b.orientation()?;
        Some(Scattered { b, width: at("Width"), height: at("Height"), depth: at("Depth"), hpos: at("HPos") })
    }

    /// `updateAverageGroundHeight`.
    fn update_average_ground_height(&mut self, w: &Region, cbb: &BoundingBox, offset: i32) -> bool {
        if self.hpos >= 0 {
            return true;
        }
        let (mut total, mut count) = (0, 0);
        for z in self.b.bb.min_z..=self.b.bb.max_z {
            for x in self.b.bb.min_x..=self.b.bb.max_x {
                if cbb.is_inside(P::new(x, 64, z)) {
                    total += w.height_at(Hm::MotionBlockingNoLeaves, x, z);
                    count += 1;
                }
            }
        }
        if count == 0 {
            return false;
        }
        self.hpos = total / count;
        let dy = self.hpos - self.b.bb.min_y + offset;
        self.b.bb.move_by(0, dy, 0);
        true
    }

    /// `updateHeightPositionToLowestGroundHeight`.
    fn update_to_lowest_ground_height(&mut self, w: &Region, offset: i32) -> bool {
        if self.hpos >= 0 {
            return true;
        }
        let mut lowest = w.max_y() + 1;
        let mut found = false;
        for z in self.b.bb.min_z..=self.b.bb.max_z {
            for x in self.b.bb.min_x..=self.b.bb.max_x {
                lowest = lowest.min(w.height_at(Hm::MotionBlockingNoLeaves, x, z));
                found = true;
            }
        }
        if !found {
            return false;
        }
        self.hpos = lowest;
        let dy = self.hpos - self.b.bb.min_y + offset;
        self.b.bb.move_by(0, dy, 0);
        true
    }
}

macro_rules! piece_impl {
    () => {
        fn base(&self) -> &PieceBase {
            &self.s.b
        }
        fn base_mut(&mut self) -> &mut PieceBase {
            &mut self.s.b
        }
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    };
}

// ---------------------------------------------------------------- desert pyramid

pub struct DesertPyramid {
    pub s: Scattered,
    has_placed_chest: [bool; 4],
    sand: Vec<P>,
    roof: P,
}

pub fn desert_pyramid(gc: &mut Gc) -> Option<Vec<Box<dyn Piece>>> {
    if !gc.could_exist_on_top_of_chunk_center() || gc.lowest_y(21, 21) < gc.g.settings.sea_level {
        return None;
    }
    let p = gc.on_top_of_chunk_center_unchecked(Hm::WorldSurfaceWg);
    if !gc.is_valid_biome(p) {
        return None;
    }
    let d = Dir::random_horizontal(&mut gc.random);
    let s = Scattered::new("tedp", gc.cx * 16, 64, gc.cz * 16, 21, 15, 21, d);
    Some(vec![Box::new(DesertPyramid { s, has_placed_chest: [false; 4], sand: Vec::new(), roof: P::new(0, 0, 0) })])
}

impl Piece for DesertPyramid {
    piece_impl!();

    fn save(&self, t: &mut Compound) {
        self.s.save(t);
        for i in 0..4 {
            t.insert(format!("hasPlacedChest{i}"), Tag::Byte(self.has_placed_chest[i] as i8));
        }
    }

    fn place(&mut self, w: &mut Region, _g: &Generator, r: &mut Random, cbb: &BoundingBox, _ref_pos: P) {
        let offset = -r.next_int_bound(3);
        if !self.s.update_to_lowest_ground_height(w, offset) {
            return;
        }
        let (width, depth) = (self.s.width, self.s.depth);
        {
            let b = &self.s.b;

            b.fill(w, cbb, 0, -4, 0, width - 1, 0, depth - 1, bs!("sandstone"), bs!("sandstone"), false);

            for pos in 1..=9 {
                b.fill(w, cbb, pos, pos, pos, width - 1 - pos, pos, depth - 1 - pos, bs!("sandstone"), bs!("sandstone"), false);
                b.fill(w, cbb, pos + 1, pos, pos + 1, width - 2 - pos, pos, depth - 2 - pos, bs!("air"), bs!("air"), false);
            }

            for x in 0..width {
                for z in 0..depth {
                    b.fill_column_down(w, bs!("sandstone"), x, -5, z, cbb);
                }
            }

            let mut north_stairs = bs!("sandstone_stairs[facing=north]");
            let mut south_stairs = bs!("sandstone_stairs[facing=south]");
            let mut east_stairs = bs!("sandstone_stairs[facing=east]");
            let mut west_stairs = bs!("sandstone_stairs[facing=west]");
            b.fill(w, cbb, 0, 0, 0, 4, 9, 4, bs!("sandstone"), bs!("air"), false);
            b.fill(w, cbb, 1, 10, 1, 3, 10, 3, bs!("sandstone"), bs!("sandstone"), false);
            b.place(w, north_stairs, 2, 10, 0, cbb);
            b.place(w, south_stairs, 2, 10, 4, cbb);
            b.place(w, east_stairs, 0, 10, 2, cbb);
            b.place(w, west_stairs, 4, 10, 2, cbb);
            b.fill(w, cbb, width - 5, 0, 0, width - 1, 9, 4, bs!("sandstone"), bs!("air"), false);
            b.fill(w, cbb, width - 4, 10, 1, width - 2, 10, 3, bs!("sandstone"), bs!("sandstone"), false);
            b.place(w, north_stairs, width - 3, 10, 0, cbb);
            b.place(w, south_stairs, width - 3, 10, 4, cbb);
            b.place(w, east_stairs, width - 5, 10, 2, cbb);
            b.place(w, west_stairs, width - 1, 10, 2, cbb);
            b.fill(w, cbb, 8, 0, 0, 12, 4, 4, bs!("sandstone"), bs!("air"), false);
            b.fill(w, cbb, 9, 1, 0, 11, 3, 4, bs!("air"), bs!("air"), false);
            b.place(w, bs!("cut_sandstone"), 9, 1, 1, cbb);
            b.place(w, bs!("cut_sandstone"), 9, 2, 1, cbb);
            b.place(w, bs!("cut_sandstone"), 9, 3, 1, cbb);
            b.place(w, bs!("cut_sandstone"), 10, 3, 1, cbb);
            b.place(w, bs!("cut_sandstone"), 11, 3, 1, cbb);
            b.place(w, bs!("cut_sandstone"), 11, 2, 1, cbb);
            b.place(w, bs!("cut_sandstone"), 11, 1, 1, cbb);
            b.fill(w, cbb, 4, 1, 1, 8, 3, 3, bs!("sandstone"), bs!("air"), false);
            b.fill(w, cbb, 4, 1, 2, 8, 2, 2, bs!("air"), bs!("air"), false);
            b.fill(w, cbb, 12, 1, 1, 16, 3, 3, bs!("sandstone"), bs!("air"), false);
            b.fill(w, cbb, 12, 1, 2, 16, 2, 2, bs!("air"), bs!("air"), false);
            b.fill(w, cbb, 5, 4, 5, width - 6, 4, depth - 6, bs!("sandstone"), bs!("sandstone"), false);
            b.fill(w, cbb, 9, 4, 9, 11, 4, 11, bs!("air"), bs!("air"), false);
            b.fill(w, cbb, 8, 1, 8, 8, 3, 8, bs!("cut_sandstone"), bs!("cut_sandstone"), false);
            b.fill(w, cbb, 12, 1, 8, 12, 3, 8, bs!("cut_sandstone"), bs!("cut_sandstone"), false);
            b.fill(w, cbb, 8, 1, 12, 8, 3, 12, bs!("cut_sandstone"), bs!("cut_sandstone"), false);
            b.fill(w, cbb, 12, 1, 12, 12, 3, 12, bs!("cut_sandstone"), bs!("cut_sandstone"), false);
            b.fill(w, cbb, 1, 1, 5, 4, 4, 11, bs!("sandstone"), bs!("sandstone"), false);
            b.fill(w, cbb, width - 5, 1, 5, width - 2, 4, 11, bs!("sandstone"), bs!("sandstone"), false);
            b.fill(w, cbb, 6, 7, 9, 6, 7, 11, bs!("sandstone"), bs!("sandstone"), false);
            b.fill(w, cbb, width - 7, 7, 9, width - 7, 7, 11, bs!("sandstone"), bs!("sandstone"), false);
            b.fill(w, cbb, 5, 5, 9, 5, 7, 11, bs!("cut_sandstone"), bs!("cut_sandstone"), false);
            b.fill(w, cbb, width - 6, 5, 9, width - 6, 7, 11, bs!("cut_sandstone"), bs!("cut_sandstone"), false);
            b.place(w, bs!("air"), 5, 5, 10, cbb);
            b.place(w, bs!("air"), 5, 6, 10, cbb);
            b.place(w, bs!("air"), 6, 6, 10, cbb);
            b.place(w, bs!("air"), width - 6, 5, 10, cbb);
            b.place(w, bs!("air"), width - 6, 6, 10, cbb);
            b.place(w, bs!("air"), width - 7, 6, 10, cbb);
            b.fill(w, cbb, 2, 4, 4, 2, 6, 4, bs!("air"), bs!("air"), false);
            b.fill(w, cbb, width - 3, 4, 4, width - 3, 6, 4, bs!("air"), bs!("air"), false);
            b.place(w, north_stairs, 2, 4, 5, cbb);
            b.place(w, north_stairs, 2, 3, 4, cbb);
            b.place(w, north_stairs, width - 3, 4, 5, cbb);
            b.place(w, north_stairs, width - 3, 3, 4, cbb);
            b.fill(w, cbb, 1, 1, 3, 2, 2, 3, bs!("sandstone"), bs!("sandstone"), false);
            b.fill(w, cbb, width - 3, 1, 3, width - 2, 2, 3, bs!("sandstone"), bs!("sandstone"), false);
            b.place(w, bs!("sandstone"), 1, 1, 2, cbb);
            b.place(w, bs!("sandstone"), width - 2, 1, 2, cbb);
            b.place(w, bs!("sandstone_slab"), 1, 2, 2, cbb);
            b.place(w, bs!("sandstone_slab"), width - 2, 2, 2, cbb);
            b.place(w, west_stairs, 2, 1, 2, cbb);
            b.place(w, east_stairs, width - 3, 1, 2, cbb);
            b.fill(w, cbb, 4, 3, 5, 4, 3, 17, bs!("sandstone"), bs!("sandstone"), false);
            b.fill(w, cbb, width - 5, 3, 5, width - 5, 3, 17, bs!("sandstone"), bs!("sandstone"), false);
            b.fill(w, cbb, 3, 1, 5, 4, 2, 16, bs!("air"), bs!("air"), false);
            b.fill(w, cbb, width - 6, 1, 5, width - 5, 2, 16, bs!("air"), bs!("air"), false);

            for z in (5..=17).step_by((2) as usize) {
                b.place(w, bs!("cut_sandstone"), 4, 1, z, cbb);
                b.place(w, bs!("chiseled_sandstone"), 4, 2, z, cbb);
                b.place(w, bs!("cut_sandstone"), width - 5, 1, z, cbb);
                b.place(w, bs!("chiseled_sandstone"), width - 5, 2, z, cbb);
            }

            b.place(w, bs!("orange_terracotta"), 10, 0, 7, cbb);
            b.place(w, bs!("orange_terracotta"), 10, 0, 8, cbb);
            b.place(w, bs!("orange_terracotta"), 9, 0, 9, cbb);
            b.place(w, bs!("orange_terracotta"), 11, 0, 9, cbb);
            b.place(w, bs!("orange_terracotta"), 8, 0, 10, cbb);
            b.place(w, bs!("orange_terracotta"), 12, 0, 10, cbb);
            b.place(w, bs!("orange_terracotta"), 7, 0, 10, cbb);
            b.place(w, bs!("orange_terracotta"), 13, 0, 10, cbb);
            b.place(w, bs!("orange_terracotta"), 9, 0, 11, cbb);
            b.place(w, bs!("orange_terracotta"), 11, 0, 11, cbb);
            b.place(w, bs!("orange_terracotta"), 10, 0, 12, cbb);
            b.place(w, bs!("orange_terracotta"), 10, 0, 13, cbb);
            b.place(w, bs!("blue_terracotta"), 10, 0, 10, cbb);

            for x in (0..=width - 1).step_by((width - 1) as usize) {
                b.place(w, bs!("cut_sandstone"), x, 2, 1, cbb);
                b.place(w, bs!("orange_terracotta"), x, 2, 2, cbb);
                b.place(w, bs!("cut_sandstone"), x, 2, 3, cbb);
                b.place(w, bs!("cut_sandstone"), x, 3, 1, cbb);
                b.place(w, bs!("orange_terracotta"), x, 3, 2, cbb);
                b.place(w, bs!("cut_sandstone"), x, 3, 3, cbb);
                b.place(w, bs!("orange_terracotta"), x, 4, 1, cbb);
                b.place(w, bs!("chiseled_sandstone"), x, 4, 2, cbb);
                b.place(w, bs!("orange_terracotta"), x, 4, 3, cbb);
                b.place(w, bs!("cut_sandstone"), x, 5, 1, cbb);
                b.place(w, bs!("orange_terracotta"), x, 5, 2, cbb);
                b.place(w, bs!("cut_sandstone"), x, 5, 3, cbb);
                b.place(w, bs!("orange_terracotta"), x, 6, 1, cbb);
                b.place(w, bs!("chiseled_sandstone"), x, 6, 2, cbb);
                b.place(w, bs!("orange_terracotta"), x, 6, 3, cbb);
                b.place(w, bs!("orange_terracotta"), x, 7, 1, cbb);
                b.place(w, bs!("orange_terracotta"), x, 7, 2, cbb);
                b.place(w, bs!("orange_terracotta"), x, 7, 3, cbb);
                b.place(w, bs!("cut_sandstone"), x, 8, 1, cbb);
                b.place(w, bs!("cut_sandstone"), x, 8, 2, cbb);
                b.place(w, bs!("cut_sandstone"), x, 8, 3, cbb);
            }

            for x in (2..=width - 3).step_by((width - 3 - 2) as usize) {
                b.place(w, bs!("cut_sandstone"), x - 1, 2, 0, cbb);
                b.place(w, bs!("orange_terracotta"), x, 2, 0, cbb);
                b.place(w, bs!("cut_sandstone"), x + 1, 2, 0, cbb);
                b.place(w, bs!("cut_sandstone"), x - 1, 3, 0, cbb);
                b.place(w, bs!("orange_terracotta"), x, 3, 0, cbb);
                b.place(w, bs!("cut_sandstone"), x + 1, 3, 0, cbb);
                b.place(w, bs!("orange_terracotta"), x - 1, 4, 0, cbb);
                b.place(w, bs!("chiseled_sandstone"), x, 4, 0, cbb);
                b.place(w, bs!("orange_terracotta"), x + 1, 4, 0, cbb);
                b.place(w, bs!("cut_sandstone"), x - 1, 5, 0, cbb);
                b.place(w, bs!("orange_terracotta"), x, 5, 0, cbb);
                b.place(w, bs!("cut_sandstone"), x + 1, 5, 0, cbb);
                b.place(w, bs!("orange_terracotta"), x - 1, 6, 0, cbb);
                b.place(w, bs!("chiseled_sandstone"), x, 6, 0, cbb);
                b.place(w, bs!("orange_terracotta"), x + 1, 6, 0, cbb);
                b.place(w, bs!("orange_terracotta"), x - 1, 7, 0, cbb);
                b.place(w, bs!("orange_terracotta"), x, 7, 0, cbb);
                b.place(w, bs!("orange_terracotta"), x + 1, 7, 0, cbb);
                b.place(w, bs!("cut_sandstone"), x - 1, 8, 0, cbb);
                b.place(w, bs!("cut_sandstone"), x, 8, 0, cbb);
                b.place(w, bs!("cut_sandstone"), x + 1, 8, 0, cbb);
            }

            b.fill(w, cbb, 8, 4, 0, 12, 6, 0, bs!("cut_sandstone"), bs!("cut_sandstone"), false);
            b.place(w, bs!("air"), 8, 6, 0, cbb);
            b.place(w, bs!("air"), 12, 6, 0, cbb);
            b.place(w, bs!("orange_terracotta"), 9, 5, 0, cbb);
            b.place(w, bs!("chiseled_sandstone"), 10, 5, 0, cbb);
            b.place(w, bs!("orange_terracotta"), 11, 5, 0, cbb);
            b.fill(w, cbb, 8, -14, 8, 12, -11, 12, bs!("cut_sandstone"), bs!("cut_sandstone"), false);
            b.fill(w, cbb, 8, -10, 8, 12, -10, 12, bs!("chiseled_sandstone"), bs!("chiseled_sandstone"), false);
            b.fill(w, cbb, 8, -9, 8, 12, -9, 12, bs!("cut_sandstone"), bs!("cut_sandstone"), false);
            b.fill(w, cbb, 8, -8, 8, 12, -1, 12, bs!("sandstone"), bs!("sandstone"), false);
            b.fill(w, cbb, 9, -11, 9, 11, -1, 11, bs!("air"), bs!("air"), false);
            b.place(w, bs!("stone_pressure_plate"), 10, -11, 10, cbb);
            b.fill(w, cbb, 9, -13, 9, 11, -13, 11, bs!("tnt"), bs!("air"), false);
            b.place(w, bs!("air"), 8, -11, 10, cbb);
            b.place(w, bs!("air"), 8, -10, 10, cbb);
            b.place(w, bs!("chiseled_sandstone"), 7, -10, 10, cbb);
            b.place(w, bs!("cut_sandstone"), 7, -11, 10, cbb);
            b.place(w, bs!("air"), 12, -11, 10, cbb);
            b.place(w, bs!("air"), 12, -10, 10, cbb);
            b.place(w, bs!("chiseled_sandstone"), 13, -10, 10, cbb);
            b.place(w, bs!("cut_sandstone"), 13, -11, 10, cbb);
            b.place(w, bs!("air"), 10, -11, 8, cbb);
            b.place(w, bs!("air"), 10, -10, 8, cbb);
            b.place(w, bs!("chiseled_sandstone"), 10, -10, 7, cbb);
            b.place(w, bs!("cut_sandstone"), 10, -11, 7, cbb);
            b.place(w, bs!("air"), 10, -11, 12, cbb);
            b.place(w, bs!("air"), 10, -10, 12, cbb);
            b.place(w, bs!("chiseled_sandstone"), 10, -10, 13, cbb);
            b.place(w, bs!("cut_sandstone"), 10, -11, 13, cbb);

            for direction in Dir::HORIZONTAL {
                if !self.has_placed_chest[direction.data_2d() as usize] {
                    let xo = direction.step().0 * 2;
                    let zo = direction.step().2 * 2;
                    self.has_placed_chest[direction.data_2d() as usize] = b.create_chest(w, cbb, r, 10 + xo, -11, 10 + zo, "minecraft:chests/desert_pyramid");
                }
            }

            self.add_cellar(w, cbb);
        }
    }
}

impl DesertPyramid {
    fn add_cellar(&mut self, w: &mut Region, cbb: &BoundingBox) {
        let (x, y, z) = (16, -4, 13);
        self.add_cellar_stairs(w, cbb, x, y, z);
        self.add_cellar_room(w, cbb, x, y, z);
    }

    fn add_cellar_stairs(&mut self, w: &mut Region, cbb: &BoundingBox, x: i32, y: i32, z: i32) {
        let b = &self.s.b;
        let stairs = bs!("sandstone_stairs[facing=west]");
        b.place(w, stairs, 13, -1, 17, cbb);
        b.place(w, stairs, 14, -2, 17, cbb);
        b.place(w, stairs, 15, -3, 17, cbb);
        let sand = bs!("sand");
        let sand_stone = bs!("sandstone");
        let variant = w.random.next_bool();
        b.place(w, sand, x - 4, y + 4, z + 4, cbb);
        b.place(w, sand, x - 3, y + 4, z + 4, cbb);
        b.place(w, sand, x - 2, y + 4, z + 4, cbb);
        b.place(w, sand, x - 1, y + 4, z + 4, cbb);
        b.place(w, sand, x, y + 4, z + 4, cbb);
        b.place(w, sand, x - 2, y + 3, z + 4, cbb);
        b.place(w, if variant { sand } else { sand_stone }, x - 1, y + 3, z + 4, cbb);
        b.place(w, if !variant { sand } else { sand_stone }, x, y + 3, z + 4, cbb);
        b.place(w, sand, x - 1, y + 2, z + 4, cbb);
        b.place(w, sand_stone, x, y + 2, z + 4, cbb);
        b.place(w, sand, x, y + 1, z + 4, cbb);
    }

    fn add_cellar_room(&mut self, w: &mut Region, cbb: &BoundingBox, x: i32, y: i32, z: i32) {
        let cut = bs!("cut_sandstone");
        let chiseled = bs!("chiseled_sandstone");
        {
            let b = &self.s.b;
            b.fill(w, cbb, x - 3, y + 1, z - 3, x - 3, y + 1, z + 2, cut, cut, true);
            b.fill(w, cbb, x + 3, y + 1, z - 3, x + 3, y + 1, z + 2, cut, cut, true);
            b.fill(w, cbb, x - 3, y + 1, z - 3, x + 3, y + 1, z - 2, cut, cut, true);
            b.fill(w, cbb, x - 3, y + 1, z + 3, x + 3, y + 1, z + 3, cut, cut, true);
            b.fill(w, cbb, x - 3, y + 2, z - 3, x - 3, y + 2, z + 2, chiseled, chiseled, true);
            b.fill(w, cbb, x + 3, y + 2, z - 3, x + 3, y + 2, z + 2, chiseled, chiseled, true);
            b.fill(w, cbb, x - 3, y + 2, z - 3, x + 3, y + 2, z - 2, chiseled, chiseled, true);
            b.fill(w, cbb, x - 3, y + 2, z + 3, x + 3, y + 2, z + 3, chiseled, chiseled, true);
            b.fill(w, cbb, x - 3, -1, z - 3, x - 3, -1, z + 2, cut, cut, true);
            b.fill(w, cbb, x + 3, -1, z - 3, x + 3, -1, z + 2, cut, cut, true);
            b.fill(w, cbb, x - 3, -1, z - 3, x + 3, -1, z - 2, cut, cut, true);
            b.fill(w, cbb, x - 3, -1, z + 3, x + 3, -1, z + 3, cut, cut, true);
        }
        self.place_sand_box(x - 2, y + 1, z - 2, x + 2, y + 3, z + 2);
        self.place_collapsed_roof(w, cbb, x - 2, y + 4, z - 2, x + 2, z + 2);
        let orange = bs!("orange_terracotta");
        let blue = bs!("blue_terracotta");
        let b = self.s.b.clone();
        b.place(w, blue, x, y, z, cbb);
        b.place(w, orange, x + 1, y, z - 1, cbb);
        b.place(w, orange, x + 1, y, z + 1, cbb);
        b.place(w, orange, x - 1, y, z - 1, cbb);
        b.place(w, orange, x - 1, y, z + 1, cbb);
        b.place(w, orange, x + 2, y, z, cbb);
        b.place(w, orange, x - 2, y, z, cbb);
        b.place(w, orange, x, y, z + 2, cbb);
        b.place(w, orange, x, y, z - 2, cbb);
        b.place(w, orange, x + 3, y, z, cbb);
        self.place_sand(x + 3, y + 1, z);
        self.place_sand(x + 3, y + 2, z);
        b.place(w, cut, x + 4, y + 1, z, cbb);
        b.place(w, chiseled, x + 4, y + 2, z, cbb);
        b.place(w, orange, x - 3, y, z, cbb);
        self.place_sand(x - 3, y + 1, z);
        self.place_sand(x - 3, y + 2, z);
        b.place(w, cut, x - 4, y + 1, z, cbb);
        b.place(w, chiseled, x - 4, y + 2, z, cbb);
        b.place(w, orange, x, y, z + 3, cbb);
        self.place_sand(x, y + 1, z + 3);
        self.place_sand(x, y + 2, z + 3);
        b.place(w, orange, x, y, z - 3, cbb);
        self.place_sand(x, y + 1, z - 3);
        self.place_sand(x, y + 2, z - 3);
        b.place(w, cut, x, y + 1, z - 4, cbb);
        b.place(w, chiseled, x, -2, z - 4, cbb);
    }

    fn place_sand(&mut self, x: i32, y: i32, z: i32) {
        let p = self.s.b.world_pos(x, y, z);
        self.sand.push(p);
    }

    fn place_sand_box(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    self.place_sand(x, y, z);
                }
            }
        }
    }

    fn place_collapsed_roof(&mut self, w: &mut Region, cbb: &BoundingBox, x0: i32, y0: i32, z0: i32, x1: i32, z1: i32) {
        let b = &self.s.b;
        for x in x0..=x1 {
            for z in z0..=z1 {
                let s = if w.random.next_float() < 0.33 { bs!("sandstone") } else { bs!("sand") };
                b.place(w, s, x, y0, z, cbb);
            }
        }
        let p = b.world_pos(x0, y0, z0);
        let mut r = Random::legacy(w.seed).fork_positional().at(p.x, p.y, p.z);
        let rx = r.next_int_bound(x1 - x0 + 1) + x0;
        let rz = r.next_int_bound(z1 - z0 + 1) + z0;
        self.roof = P::new(b.world_x(rx, rz), b.world_y(y0), b.world_z(rx, rz));
    }
}

/// `DesertPyramidStructure.afterPlace`: suspicious sand in the cellar.
pub fn desert_pyramid_after_place(start: &mut Start, w: &mut Region, cbb: &BoundingBox) {
    let center = start.pieces_box().center();
    let mut unique: Vec<P> = Vec::new();
    for p in &start.pieces {
        if let Some(d) = p.as_any().downcast_ref::<DesertPyramid>() {
            unique.extend(d.sand.iter().copied());
            place_suspicious_sand(cbb, w, d.roof);
        }
    }
    // SortedArraySet ordered by Vec3i.compareTo: y, then z, then x.
    unique.sort_by_key(|p| (p.y, p.z, p.x));
    unique.dedup();
    let mut r = Random::legacy(w.seed).fork_positional().at(center.x, center.y, center.z);
    crate::world::worldgen::feature::level::shuffle(&mut unique, &mut r);
    let mut n = (unique.len() as i32).min(r.next_int_bound(3) + 5);
    for p in unique {
        if n > 0 {
            n -= 1;
            place_suspicious_sand(cbb, w, p);
        } else if cbb.is_inside(p) {
            w.set2(p, bs!("sand"));
        }
    }
}

fn place_suspicious_sand(cbb: &BoundingBox, w: &mut Region, p: P) {
    if cbb.is_inside(p) {
        w.set2(p, bs!("suspicious_sand"));
        if w.has_block_entity_at(p) {
            let mut data = Compound::new();
            data.insert("id", Tag::String("minecraft:brushable_block".into()));
            data.insert("LootTable", Tag::String("minecraft:archaeology/desert_pyramid".into()));
            data.insert("LootTableSeed", Tag::Long(p.as_long()));
            w.set_block_entity(p, data);
        }
    }
}

// ---------------------------------------------------------------- jungle temple

pub struct JungleTemple {
    pub s: Scattered,
    placed_main_chest: bool,
    placed_hidden_chest: bool,
    placed_trap1: bool,
    placed_trap2: bool,
}

pub fn jungle_temple(gc: &mut Gc) -> Option<Vec<Box<dyn Piece>>> {
    if !gc.could_exist_on_top_of_chunk_center() || gc.lowest_y(12, 15) < gc.g.settings.sea_level {
        return None;
    }
    let p = gc.on_top_of_chunk_center_unchecked(Hm::WorldSurfaceWg);
    if !gc.is_valid_biome(p) {
        return None;
    }
    let d = Dir::random_horizontal(&mut gc.random);
    let s = Scattered::new("tejp", gc.cx * 16, 64, gc.cz * 16, 12, 10, 15, d);
    Some(vec![Box::new(JungleTemple { s, placed_main_chest: false, placed_hidden_chest: false, placed_trap1: false, placed_trap2: false })])
}

/// `MossStoneSelector`.
fn stone_selector(r: &mut Random, _x: i32, _y: i32, _z: i32, _edge: bool) -> u16 {
    if r.next_float() < 0.4 { bs!("cobblestone") } else { bs!("mossy_cobblestone") }
}

impl Piece for JungleTemple {
    piece_impl!();

    fn save(&self, t: &mut Compound) {
        self.s.save(t);
        t.insert("placedMainChest", Tag::Byte(self.placed_main_chest as i8));
        t.insert("placedHiddenChest", Tag::Byte(self.placed_hidden_chest as i8));
        t.insert("placedTrap1", Tag::Byte(self.placed_trap1 as i8));
        t.insert("placedTrap2", Tag::Byte(self.placed_trap2 as i8));
    }

    fn place(&mut self, w: &mut Region, _g: &Generator, r: &mut Random, cbb: &BoundingBox, _ref_pos: P) {
        if !self.s.update_average_ground_height(w, cbb, 0) {
            return;
        }
        let (width, depth) = (self.s.width, self.s.depth);
        let mut stone_selector = stone_selector;
        let b = &self.s.b;

        b.fill_with(w, cbb, 0, -4, 0, width - 1, 0, depth - 1, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 2, 1, 2, 9, 2, 2, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 2, 1, 12, 9, 2, 12, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 2, 1, 3, 2, 2, 11, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 9, 1, 3, 9, 2, 11, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 1, 3, 1, 10, 6, 1, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 1, 3, 13, 10, 6, 13, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 1, 3, 2, 1, 6, 12, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 10, 3, 2, 10, 6, 12, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 2, 3, 2, 9, 3, 12, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 2, 6, 2, 9, 6, 12, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 3, 7, 3, 8, 7, 11, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 4, 8, 4, 7, 8, 10, false, r, &mut stone_selector);
        b.air_box(w, cbb, 3, 1, 3, 8, 2, 11);
        b.air_box(w, cbb, 4, 3, 6, 7, 3, 9);
        b.air_box(w, cbb, 2, 4, 2, 9, 5, 12);
        b.air_box(w, cbb, 4, 6, 5, 7, 6, 9);
        b.air_box(w, cbb, 5, 7, 6, 6, 7, 8);
        b.air_box(w, cbb, 5, 1, 2, 6, 2, 2);
        b.air_box(w, cbb, 5, 2, 12, 6, 2, 12);
        b.air_box(w, cbb, 5, 5, 1, 6, 5, 1);
        b.air_box(w, cbb, 5, 5, 13, 6, 5, 13);
        b.place(w, bs!("air"), 1, 5, 5, cbb);
        b.place(w, bs!("air"), 10, 5, 5, cbb);
        b.place(w, bs!("air"), 1, 5, 9, cbb);
        b.place(w, bs!("air"), 10, 5, 9, cbb);

        for z in (0..=14).step_by((14) as usize) {
            b.fill_with(w, cbb, 2, 4, z, 2, 5, z, false, r, &mut stone_selector);
            b.fill_with(w, cbb, 4, 4, z, 4, 5, z, false, r, &mut stone_selector);
            b.fill_with(w, cbb, 7, 4, z, 7, 5, z, false, r, &mut stone_selector);
            b.fill_with(w, cbb, 9, 4, z, 9, 5, z, false, r, &mut stone_selector);
        }

        b.fill_with(w, cbb, 5, 6, 0, 6, 6, 0, false, r, &mut stone_selector);

        for x in (0..=11).step_by((11) as usize) {
            for z in (2..=12).step_by((2) as usize) {
                b.fill_with(w, cbb, x, 4, z, x, 5, z, false, r, &mut stone_selector);
            }

            b.fill_with(w, cbb, x, 6, 5, x, 6, 5, false, r, &mut stone_selector);
            b.fill_with(w, cbb, x, 6, 9, x, 6, 9, false, r, &mut stone_selector);
        }

        b.fill_with(w, cbb, 2, 7, 2, 2, 9, 2, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 9, 7, 2, 9, 9, 2, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 2, 7, 12, 2, 9, 12, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 9, 7, 12, 9, 9, 12, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 4, 9, 4, 4, 9, 4, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 7, 9, 4, 7, 9, 4, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 4, 9, 10, 4, 9, 10, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 7, 9, 10, 7, 9, 10, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 5, 9, 7, 6, 9, 7, false, r, &mut stone_selector);
        let mut east_stairs = bs!("cobblestone_stairs[facing=east]");
        let mut west_stairs = bs!("cobblestone_stairs[facing=west]");
        let mut south_stairs = bs!("cobblestone_stairs[facing=south]");
        let mut north_stairs = bs!("cobblestone_stairs[facing=north]");
        b.place(w, north_stairs, 5, 9, 6, cbb);
        b.place(w, north_stairs, 6, 9, 6, cbb);
        b.place(w, south_stairs, 5, 9, 8, cbb);
        b.place(w, south_stairs, 6, 9, 8, cbb);
        b.place(w, north_stairs, 4, 0, 0, cbb);
        b.place(w, north_stairs, 5, 0, 0, cbb);
        b.place(w, north_stairs, 6, 0, 0, cbb);
        b.place(w, north_stairs, 7, 0, 0, cbb);
        b.place(w, north_stairs, 4, 1, 8, cbb);
        b.place(w, north_stairs, 4, 2, 9, cbb);
        b.place(w, north_stairs, 4, 3, 10, cbb);
        b.place(w, north_stairs, 7, 1, 8, cbb);
        b.place(w, north_stairs, 7, 2, 9, cbb);
        b.place(w, north_stairs, 7, 3, 10, cbb);
        b.fill_with(w, cbb, 4, 1, 9, 4, 1, 9, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 7, 1, 9, 7, 1, 9, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 4, 1, 10, 7, 2, 10, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 5, 4, 5, 6, 4, 5, false, r, &mut stone_selector);
        b.place(w, east_stairs, 4, 4, 5, cbb);
        b.place(w, west_stairs, 7, 4, 5, cbb);

        for i in 0..4 {
            b.place(w, south_stairs, 5, 0 - i, 6 + i, cbb);
            b.place(w, south_stairs, 6, 0 - i, 6 + i, cbb);
            b.air_box(w, cbb, 5, 0 - i, 7 + i, 6, 0 - i, 9 + i);
        }

        b.air_box(w, cbb, 1, -3, 12, 10, -1, 13);
        b.air_box(w, cbb, 1, -3, 1, 3, -1, 13);
        b.air_box(w, cbb, 1, -3, 1, 9, -1, 5);

        for z in (1..=13).step_by((2) as usize) {
            b.fill_with(w, cbb, 1, -3, z, 1, -2, z, false, r, &mut stone_selector);
        }

        for z in (2..=12).step_by((2) as usize) {
            b.fill_with(w, cbb, 1, -1, z, 3, -1, z, false, r, &mut stone_selector);
        }

        b.fill_with(w, cbb, 2, -2, 1, 5, -2, 1, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 7, -2, 1, 9, -2, 1, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 6, -3, 1, 6, -3, 1, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 6, -1, 1, 6, -1, 1, false, r, &mut stone_selector);
        b.place(w, bs!("tripwire_hook[facing=east,attached=true]"), 1, -3, 8, cbb);
        b.place(w, bs!("tripwire_hook[facing=west,attached=true]"), 4, -3, 8, cbb);
        b.place(w, bs!("tripwire[east=true,west=true,attached=true]"), 2, -3, 8, cbb);
        b.place(w, bs!("tripwire[east=true,west=true,attached=true]"), 3, -3, 8, cbb);
        let mut redstone_wire_ns = bs!("redstone_wire[north=side,south=side]");
        b.place(w, redstone_wire_ns, 5, -3, 7, cbb);
        b.place(w, redstone_wire_ns, 5, -3, 6, cbb);
        b.place(w, redstone_wire_ns, 5, -3, 5, cbb);
        b.place(w, redstone_wire_ns, 5, -3, 4, cbb);
        b.place(w, redstone_wire_ns, 5, -3, 3, cbb);
        b.place(w, redstone_wire_ns, 5, -3, 2, cbb);
        b.place(w, bs!("redstone_wire[north=side,west=side]"), 5, -3, 1, cbb);
        b.place(w, bs!("redstone_wire[east=side,west=side]"), 4, -3, 1, cbb);
        b.place(w, bs!("mossy_cobblestone"), 3, -3, 1, cbb);
        if !self.placed_trap1 {
            self.placed_trap1 = b.create_dispenser(w, cbb, r, 3, -2, 1, Dir::North, "minecraft:chests/jungle_temple_dispenser");
        }

        b.place(w, bs!("vine[south=true]"), 3, -2, 2, cbb);
        b.place(w, bs!("tripwire_hook[facing=north,attached=true]"), 7, -3, 1, cbb);
        b.place(w, bs!("tripwire_hook[facing=south,attached=true]"), 7, -3, 5, cbb);
        b.place(w, bs!("tripwire[north=true,south=true,attached=true]"), 7, -3, 2, cbb);
        b.place(w, bs!("tripwire[north=true,south=true,attached=true]"), 7, -3, 3, cbb);
        b.place(w, bs!("tripwire[north=true,south=true,attached=true]"), 7, -3, 4, cbb);
        b.place(w, bs!("redstone_wire[east=side,west=side]"), 8, -3, 6, cbb);
        b.place(w, bs!("redstone_wire[west=side,south=side]"), 9, -3, 6, cbb);
        b.place(w, bs!("redstone_wire[north=side,south=up]"), 9, -3, 5, cbb);
        b.place(w, bs!("mossy_cobblestone"), 9, -3, 4, cbb);
        b.place(w, redstone_wire_ns, 9, -2, 4, cbb);
        if !self.placed_trap2 {
            self.placed_trap2 = b.create_dispenser(w, cbb, r, 9, -2, 3, Dir::West, "minecraft:chests/jungle_temple_dispenser");
        }

        b.place(w, bs!("vine[east=true]"), 8, -1, 3, cbb);
        b.place(w, bs!("vine[east=true]"), 8, -2, 3, cbb);
        if !self.placed_main_chest {
            self.placed_main_chest = b.create_chest(w, cbb, r, 8, -3, 3, "minecraft:chests/jungle_temple");
        }

        b.place(w, bs!("mossy_cobblestone"), 9, -3, 2, cbb);
        b.place(w, bs!("mossy_cobblestone"), 8, -3, 1, cbb);
        b.place(w, bs!("mossy_cobblestone"), 4, -3, 5, cbb);
        b.place(w, bs!("mossy_cobblestone"), 5, -2, 5, cbb);
        b.place(w, bs!("mossy_cobblestone"), 5, -1, 5, cbb);
        b.place(w, bs!("mossy_cobblestone"), 6, -3, 5, cbb);
        b.place(w, bs!("mossy_cobblestone"), 7, -2, 5, cbb);
        b.place(w, bs!("mossy_cobblestone"), 7, -1, 5, cbb);
        b.place(w, bs!("mossy_cobblestone"), 8, -3, 5, cbb);
        b.fill_with(w, cbb, 9, -1, 1, 9, -1, 5, false, r, &mut stone_selector);
        b.air_box(w, cbb, 8, -3, 8, 10, -1, 10);
        b.place(w, bs!("chiseled_stone_bricks"), 8, -2, 11, cbb);
        b.place(w, bs!("chiseled_stone_bricks"), 9, -2, 11, cbb);
        b.place(w, bs!("chiseled_stone_bricks"), 10, -2, 11, cbb);
        let mut lever = bs!("lever[facing=north,face=wall]");
        b.place(w, lever, 8, -2, 12, cbb);
        b.place(w, lever, 9, -2, 12, cbb);
        b.place(w, lever, 10, -2, 12, cbb);
        b.fill_with(w, cbb, 8, -3, 8, 8, -3, 10, false, r, &mut stone_selector);
        b.fill_with(w, cbb, 10, -3, 8, 10, -3, 10, false, r, &mut stone_selector);
        b.place(w, bs!("mossy_cobblestone"), 10, -2, 9, cbb);
        b.place(w, redstone_wire_ns, 8, -2, 9, cbb);
        b.place(w, redstone_wire_ns, 8, -2, 10, cbb);
        b.place(w, bs!("redstone_wire[north=side,south=side,east=side,west=side]"), 10, -1, 9, cbb);
        b.place(w, bs!("sticky_piston[facing=up]"), 9, -2, 8, cbb);
        b.place(w, bs!("sticky_piston[facing=west]"), 10, -2, 8, cbb);
        b.place(w, bs!("sticky_piston[facing=west]"), 10, -1, 8, cbb);
        b.place(w, bs!("repeater[facing=north]"), 10, -2, 10, cbb);
        if !self.placed_hidden_chest {
            self.placed_hidden_chest = b.create_chest(w, cbb, r, 9, -3, 10, "minecraft:chests/jungle_temple");
        }
    }
}

// ---------------------------------------------------------------- swamp hut

pub struct SwampHut {
    pub s: Scattered,
    spawned_witch: bool,
    spawned_cat: bool,
}

pub fn swamp_hut(gc: &mut Gc) -> Option<Vec<Box<dyn Piece>>> {
    let p = gc.on_top_of_chunk_center(Hm::WorldSurfaceWg)?;
    if !gc.is_valid_biome(p) {
        return None;
    }
    let d = Dir::random_horizontal(&mut gc.random);
    let s = Scattered::new("tesh", gc.cx * 16, 64, gc.cz * 16, 7, 7, 9, d);
    Some(vec![Box::new(SwampHut { s, spawned_witch: false, spawned_cat: false })])
}

impl Piece for SwampHut {
    piece_impl!();

    fn save(&self, t: &mut Compound) {
        self.s.save(t);
        t.insert("Witch", Tag::Byte(self.spawned_witch as i8));
        t.insert("Cat", Tag::Byte(self.spawned_cat as i8));
    }

    fn place(&mut self, w: &mut Region, _g: &Generator, _r: &mut Random, cbb: &BoundingBox, _ref_pos: P) {
        if !self.s.update_average_ground_height(w, cbb, 0) {
            return;
        }
        let b = &self.s.b;

        b.fill(w, cbb, 1, 1, 1, 5, 1, 7, bs!("spruce_planks"), bs!("spruce_planks"), false);
        b.fill(w, cbb, 1, 4, 2, 5, 4, 7, bs!("spruce_planks"), bs!("spruce_planks"), false);
        b.fill(w, cbb, 2, 1, 0, 4, 1, 0, bs!("spruce_planks"), bs!("spruce_planks"), false);
        b.fill(w, cbb, 2, 2, 2, 3, 3, 2, bs!("spruce_planks"), bs!("spruce_planks"), false);
        b.fill(w, cbb, 1, 2, 3, 1, 3, 6, bs!("spruce_planks"), bs!("spruce_planks"), false);
        b.fill(w, cbb, 5, 2, 3, 5, 3, 6, bs!("spruce_planks"), bs!("spruce_planks"), false);
        b.fill(w, cbb, 2, 2, 7, 4, 3, 7, bs!("spruce_planks"), bs!("spruce_planks"), false);
        b.fill(w, cbb, 1, 0, 2, 1, 3, 2, bs!("oak_log"), bs!("oak_log"), false);
        b.fill(w, cbb, 5, 0, 2, 5, 3, 2, bs!("oak_log"), bs!("oak_log"), false);
        b.fill(w, cbb, 1, 0, 7, 1, 3, 7, bs!("oak_log"), bs!("oak_log"), false);
        b.fill(w, cbb, 5, 0, 7, 5, 3, 7, bs!("oak_log"), bs!("oak_log"), false);
        b.place(w, bs!("oak_fence"), 2, 3, 2, cbb);
        b.place(w, bs!("oak_fence"), 3, 3, 7, cbb);
        b.place(w, bs!("air"), 1, 3, 4, cbb);
        b.place(w, bs!("air"), 5, 3, 4, cbb);
        b.place(w, bs!("air"), 5, 3, 5, cbb);
        b.place(w, bs!("potted_red_mushroom"), 1, 3, 5, cbb);
        b.place(w, bs!("crafting_table"), 3, 2, 6, cbb);
        b.place(w, bs!("cauldron"), 4, 2, 6, cbb);
        b.place(w, bs!("oak_fence"), 1, 2, 1, cbb);
        b.place(w, bs!("oak_fence"), 5, 2, 1, cbb);
        let mut north_stairs = bs!("spruce_stairs[facing=north]");
        let mut east_stairs = bs!("spruce_stairs[facing=east]");
        let mut west_stairs = bs!("spruce_stairs[facing=west]");
        let mut south_stairs = bs!("spruce_stairs[facing=south]");
        b.fill(w, cbb, 0, 4, 1, 6, 4, 1, north_stairs, north_stairs, false);
        b.fill(w, cbb, 0, 4, 2, 0, 4, 7, east_stairs, east_stairs, false);
        b.fill(w, cbb, 6, 4, 2, 6, 4, 7, west_stairs, west_stairs, false);
        b.fill(w, cbb, 0, 4, 8, 6, 4, 8, south_stairs, south_stairs, false);
        b.place(w, with_prop(north_stairs, "shape", "outer_right"), 0, 4, 1, cbb);
        b.place(w, with_prop(north_stairs, "shape", "outer_left"), 6, 4, 1, cbb);
        b.place(w, with_prop(south_stairs, "shape", "outer_left"), 0, 4, 8, cbb);
        b.place(w, with_prop(south_stairs, "shape", "outer_right"), 6, 4, 8, cbb);

        for z in (2..=7).step_by((5) as usize) {
            for x in (1..=5).step_by((4) as usize) {
                b.fill_column_down(w, bs!("oak_log"), x, -1, z, cbb);
            }
        }

        let p = b.world_pos(2, 2, 5);
        if !self.spawned_witch && cbb.is_inside(p) {
            self.spawned_witch = true;
            w.add_entity(structure_mob("minecraft:witch", p));
        }
        if !self.spawned_cat && cbb.is_inside(p) {
            self.spawned_cat = true;
            w.add_entity(structure_mob("minecraft:cat", p));
        }
    }
}

/// A mob a structure spawns (`EntitySpawnReason.STRUCTURE`, persistent), left in the proto
/// chunk's entity list for the mob code to finish (`finalizeSpawn`).
pub fn structure_mob(id: &str, p: P) -> Compound {
    let mut c = Compound::new();
    c.insert("id", Tag::String(id.into()));
    c.insert("Pos", Tag::List(6, vec![Tag::Double(p.x as f64 + 0.5), Tag::Double(p.y as f64), Tag::Double(p.z as f64 + 0.5)]));
    c.insert("Rotation", Tag::List(5, vec![Tag::Float(0.0), Tag::Float(0.0)]));
    c.insert("PersistenceRequired", Tag::Byte(1));
    c.insert("SpawnReason", Tag::String("structure".into()));
    c
}

// ---------------------------------------------------------------- buried treasure

pub struct BuriedTreasure {
    pub b: PieceBase,
}

pub fn buried_treasure(gc: &mut Gc) -> Option<Vec<Box<dyn Piece>>> {
    let p = gc.on_top_of_chunk_center(Hm::OceanFloorWg)?;
    if !gc.is_valid_biome(p) {
        return None;
    }
    let o = P::new(gc.cx * 16 + 9, 90, gc.cz * 16 + 9);
    Some(vec![Box::new(BuriedTreasure { b: PieceBase::new("btp", 0, BoundingBox::at(o)) })])
}

impl Piece for BuriedTreasure {
    fn base(&self) -> &PieceBase {
        &self.b
    }
    fn base_mut(&mut self) -> &mut PieceBase {
        &mut self.b
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn place(&mut self, w: &mut Region, _g: &Generator, r: &mut Random, cbb: &BoundingBox, _ref_pos: P) {
        let liquid = |s: u16| matches!(crate::world::worldgen::feature::level::block_name(s), "water" | "lava");
        let y = w.height_at(Hm::OceanFloorWg, self.b.bb.min_x, self.b.bb.min_z);
        let mut p = P::new(self.b.bb.min_x, y, self.b.bb.min_z);
        while p.y > w.min_y {
            let current = w.get(p);
            let below = w.get(p.below());
            if matches!(crate::world::worldgen::feature::level::block_name(below), "sandstone" | "stone" | "andesite" | "granite" | "diorite") {
                let soft = if !is_air(current) && !liquid(current) { current } else { bs!("sand") };
                for d in Dir::ALL {
                    let q = p.rel(d);
                    let s = w.get(q);
                    if is_air(s) || liquid(s) {
                        let sb = w.get(q.below());
                        if (is_air(sb) || liquid(sb)) && d != Dir::Up {
                            w.set3(q, below);
                        } else {
                            w.set3(q, soft);
                        }
                    }
                }
                self.b.bb = BoundingBox::at(p);
                create_chest(w, cbb, r, p, "minecraft:chests/buried_treasure", None);
                return;
            }
            p = p.below();
        }
    }
}

/// The piece as it was saved.
pub fn read(id: &str, c: &Compound) -> Option<Box<dyn Piece>> {
    Some(match id {
        "tedp" => {
            let has_placed_chest = std::array::from_fn(|i| c.bool(&format!("hasPlacedChest{i}")));
            Box::new(DesertPyramid { s: Scattered::read("tedp", c)?, has_placed_chest, sand: Vec::new(), roof: P::new(0, 0, 0) })
        }
        "tejp" => Box::new(JungleTemple {
            s: Scattered::read("tejp", c)?,
            placed_main_chest: c.bool("placedMainChest"),
            placed_hidden_chest: c.bool("placedHiddenChest"),
            placed_trap1: c.bool("placedTrap1"),
            placed_trap2: c.bool("placedTrap2"),
        }),
        "tesh" => Box::new(SwampHut { s: Scattered::read("tesh", c)?, spawned_witch: c.bool("Witch"), spawned_cat: c.bool("Cat") }),
        "btp" => Box::new(BuriedTreasure { b: PieceBase::read("btp", c)? }),
        _ => return None,
    })
}
