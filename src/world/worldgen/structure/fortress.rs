//! Nether fortresses (`NetherFortressStructure`, `NetherFortressPieces`): bridges and castle
//! corridors picked by weight from a bridge crossing, at most 30 deep and 112 blocks out,
//! then moved to a random height between 48 and 70.

use super::piece::{PieceBase, bs};
use super::{BoundingBox, Gc, Piece};
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::feature::level::{Dir, P, Region, with_prop};
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::terrain::Generator;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ty {
    BridgeStraight,
    BridgeCrossing,
    RoomCrossing,
    StairsRoom,
    MonsterThrone,
    CastleEntrance,
    SmallCorridor,
    SmallCorridorCrossing,
    SmallCorridorRightTurn,
    SmallCorridorLeftTurn,
    CorridorStairs,
    CorridorTBalcony,
    StalkRoom,
}

/// `PieceWeight`: piece, weight, most placements (0 = no limit), allowed twice in a row.
/// Bridge pieces are 0..6 (`BRIDGE_PIECE_WEIGHTS`), castle pieces 6..13.
const WEIGHTS: [(Ty, i32, i32, bool); 13] = [
    (Ty::BridgeStraight, 30, 0, true),
    (Ty::BridgeCrossing, 10, 4, false),
    (Ty::RoomCrossing, 10, 4, false),
    (Ty::StairsRoom, 10, 3, false),
    (Ty::MonsterThrone, 5, 2, false),
    (Ty::CastleEntrance, 5, 1, false),
    (Ty::SmallCorridor, 25, 0, true),
    (Ty::SmallCorridorCrossing, 15, 5, false),
    (Ty::SmallCorridorRightTurn, 5, 10, false),
    (Ty::SmallCorridorLeftTurn, 5, 10, false),
    (Ty::CorridorStairs, 10, 3, true),
    (Ty::CorridorTBalcony, 7, 2, false),
    (Ty::StalkRoom, 5, 2, false),
];

#[derive(Clone, Debug)]
enum Kind {
    /// Also the start piece (saved as a bridge crossing too).
    BridgeCrossing,
    BridgeEndFiller {
        seed: i32,
    },
    BridgeStraight,
    CorridorStairs,
    CorridorTBalcony,
    CastleEntrance,
    SmallCorridorCrossing,
    SmallCorridorLeftTurn {
        chest: bool,
    },
    SmallCorridor,
    SmallCorridorRightTurn {
        chest: bool,
    },
    StalkRoom,
    MonsterThrone {
        mob: bool,
    },
    RoomCrossing,
    StairsRoom,
}

pub struct FPiece {
    b: PieceBase,
    kind: Kind,
}

impl FPiece {
    fn new(ty: &'static str, depth: i32, bb: BoundingBox, d: Dir, kind: Kind) -> FPiece {
        let mut b = PieceBase::new(ty, depth, bb);
        b.set_orientation(Some(d));
        FPiece { b, kind }
    }
}

pub fn generate(gc: &mut Gc) -> Option<Vec<Box<dyn Piece>>> {
    let (cx, cz) = (gc.cx, gc.cz);
    if !gc.is_valid_biome(P::new(cx * 16, 64, cz * 16)) {
        return None;
    }
    let r = &mut gc.random;
    let d = Dir::random_horizontal(r);
    let start = FPiece::new("nebcr", 0, PieceBase::make_bb(cx * 16 + 2, 64, cz * 16 + 2, d, 19, 10, 19), d, Kind::BridgeCrossing);
    let mut s = Layout {
        start_x: start.b.bb.min_x,
        start_z: start.b.bb.min_z,
        pieces: vec![start],
        pending: Vec::new(),
        lists: [(0..6).collect(), (6..13).collect()],
        count: [0; 13],
        previous: None,
    };
    s.add_children(0, r);
    while !s.pending.is_empty() {
        let i = r.next_int_bound(s.pending.len() as i32) as usize;
        let p = s.pending.remove(i);
        s.add_children(p, r);
    }
    // StructurePiecesBuilder.moveInsideHeights(random, 48, 70)
    let bb = BoundingBox::encapsulating(s.pieces.iter().map(|p| p.b.bb)).unwrap();
    let span = 70 - 48 + 1 - bb.y_span();
    let y0 = if span > 1 { 48 + r.next_int_bound(span) } else { 48 };
    let dy = y0 - bb.min_y;
    for p in s.pieces.iter_mut() {
        p.b.bb.move_by(0, dy, 0);
    }
    Some(s.pieces.into_iter().map(|p| Box::new(p) as Box<dyn Piece>).collect())
}

struct Layout {
    pieces: Vec<FPiece>,
    pending: Vec<usize>,
    start_x: i32,
    start_z: i32,
    /// The start piece's `availableBridgePieces` and `availableCastlePieces` (indices into
    /// `WEIGHTS`).
    lists: [Vec<usize>; 2],
    count: [i32; 13],
    previous: Option<usize>,
}

/// The parent piece's box, orientation and depth (what `addChildren` reads).
struct Src {
    bb: BoundingBox,
    o: Dir,
    depth: i32,
}

impl Layout {
    fn free(&self, b: &BoundingBox) -> bool {
        b.min_y > 10 && !self.pieces.iter().any(|p| p.b.bb.intersects(b))
    }

    fn add_children(&mut self, i: usize, r: &mut Random) {
        let (bb, o, depth, kind) = {
            let p = &self.pieces[i];
            (p.b.bb, p.b.orientation().unwrap(), p.b.gen_depth, p.kind.clone())
        };
        let s = Src { bb, o, depth };
        match kind {
            Kind::BridgeCrossing => {
                self.forward(&s, r, 8, 3, false);
                self.left(&s, r, 3, 8, false);
                self.right(&s, r, 3, 8, false);
            }
            Kind::BridgeStraight => self.forward(&s, r, 1, 3, false),
            Kind::CorridorStairs | Kind::SmallCorridor => self.forward(&s, r, 1, 0, true),
            Kind::CorridorTBalcony => {
                let z_off = if matches!(o, Dir::West | Dir::North) { 5 } else { 1 };
                let castle = r.next_int_bound(8) > 0;
                self.left(&s, r, 0, z_off, castle);
                let castle = r.next_int_bound(8) > 0;
                self.right(&s, r, 0, z_off, castle);
            }
            Kind::CastleEntrance => self.forward(&s, r, 5, 3, true),
            Kind::SmallCorridorCrossing => {
                self.forward(&s, r, 1, 0, true);
                self.left(&s, r, 0, 1, true);
                self.right(&s, r, 0, 1, true);
            }
            Kind::SmallCorridorLeftTurn { .. } => self.left(&s, r, 0, 1, true),
            Kind::SmallCorridorRightTurn { .. } => self.right(&s, r, 0, 1, true),
            Kind::StalkRoom => {
                self.forward(&s, r, 5, 3, true);
                self.forward(&s, r, 5, 11, true);
            }
            Kind::RoomCrossing => {
                self.forward(&s, r, 2, 0, false);
                self.left(&s, r, 0, 2, false);
                self.right(&s, r, 0, 2, false);
            }
            Kind::StairsRoom => self.right(&s, r, 6, 2, false),
            Kind::BridgeEndFiller { .. } | Kind::MonsterThrone { .. } => {}
        }
    }

    /// `generateChildForward`.
    fn forward(&mut self, s: &Src, r: &mut Random, x_off: i32, y_off: i32, castle: bool) {
        let b = &s.bb;
        let (x, z) = match s.o {
            Dir::North => (b.min_x + x_off, b.min_z - 1),
            Dir::South => (b.min_x + x_off, b.max_z + 1),
            Dir::West => (b.min_x - 1, b.min_z + x_off),
            _ => (b.max_x + 1, b.min_z + x_off),
        };
        self.add_piece(r, x, b.min_y + y_off, z, s.o, s.depth, castle);
    }

    /// `generateChildLeft`.
    fn left(&mut self, s: &Src, r: &mut Random, y_off: i32, z_off: i32, castle: bool) {
        let b = &s.bb;
        match s.o {
            Dir::North | Dir::South => self.add_piece(r, b.min_x - 1, b.min_y + y_off, b.min_z + z_off, Dir::West, s.depth, castle),
            _ => self.add_piece(r, b.min_x + z_off, b.min_y + y_off, b.min_z - 1, Dir::North, s.depth, castle),
        }
    }

    /// `generateChildRight`.
    fn right(&mut self, s: &Src, r: &mut Random, y_off: i32, z_off: i32, castle: bool) {
        let b = &s.bb;
        match s.o {
            Dir::North | Dir::South => self.add_piece(r, b.max_x + 1, b.min_y + y_off, b.min_z + z_off, Dir::East, s.depth, castle),
            _ => self.add_piece(r, b.min_x + z_off, b.min_y + y_off, b.max_z + 1, Dir::South, s.depth, castle),
        }
    }

    /// `generateAndAddPiece`. Out of range, vanilla still makes an end filler (drawing its
    /// seed) and throws it away.
    #[allow(clippy::too_many_arguments)]
    fn add_piece(&mut self, r: &mut Random, x: i32, y: i32, z: i32, d: Dir, depth: i32, castle: bool) {
        if (x - self.start_x).abs() <= 112 && (z - self.start_z).abs() <= 112 {
            if let Some(p) = self.generate_piece(castle as usize, r, x, y, z, d, depth + 1) {
                self.pieces.push(p);
                self.pending.push(self.pieces.len() - 1);
            }
        } else {
            self.end_filler(r, x, y, z, d, depth);
        }
    }

    /// `generatePiece`.
    #[allow(clippy::too_many_arguments)]
    fn generate_piece(&mut self, list: usize, r: &mut Random, x: i32, y: i32, z: i32, d: Dir, depth: i32) -> Option<FPiece> {
        let mut any = false;
        let mut total = 0;
        for &w in &self.lists[list] {
            let (_, weight, max, _) = WEIGHTS[w];
            if max > 0 && self.count[w] < max {
                any = true;
            }
            total += weight;
        }
        let total = if any { total } else { -1 };
        if total > 0 && depth <= 30 {
            for _ in 0..5 {
                let mut sel = r.next_int_bound(total);
                let mut i = 0;
                while i < self.lists[list].len() {
                    let w = self.lists[list][i];
                    let (ty, weight, max, in_row) = WEIGHTS[w];
                    sel -= weight;
                    if sel < 0 {
                        let can = max == 0 || self.count[w] < max;
                        if !can || (self.previous == Some(w) && !in_row) {
                            break;
                        }
                        if let Some(p) = self.create(ty, r, x, y, z, d, depth) {
                            self.count[w] += 1;
                            self.previous = Some(w);
                            if !(max == 0 || self.count[w] < max) {
                                self.lists[list].remove(i);
                            }
                            return Some(p);
                        }
                    }
                    i += 1;
                }
            }
        }
        self.end_filler(r, x, y, z, d, depth)
    }

    /// `BridgeEndFiller.createPiece`.
    fn end_filler(&self, r: &mut Random, x: i32, y: i32, z: i32, d: Dir, depth: i32) -> Option<FPiece> {
        let b = BoundingBox::orient(x, y, z, -1, -3, 0, 5, 10, 8, d);
        if !self.free(&b) {
            return None;
        }
        Some(FPiece::new("nebef", depth, b, d, Kind::BridgeEndFiller { seed: r.next_int() }))
    }

    /// `findAndCreateBridgePieceFactory`: each piece's `createPiece`.
    #[allow(clippy::too_many_arguments)]
    fn create(&self, ty: Ty, r: &mut Random, x: i32, y: i32, z: i32, d: Dir, depth: i32) -> Option<FPiece> {
        let (id, (ox, oy, w, h, dp)) = match ty {
            Ty::BridgeStraight => ("nebs", (-1, -3, 5, 10, 19)),
            Ty::BridgeCrossing => ("nebcr", (-8, -3, 19, 10, 19)),
            Ty::RoomCrossing => ("nerc", (-2, 0, 7, 9, 7)),
            Ty::StairsRoom => ("nesr", (-2, 0, 7, 11, 7)),
            Ty::MonsterThrone => ("nemt", (-2, 0, 7, 8, 9)),
            Ty::CastleEntrance => ("nece", (-5, -3, 13, 14, 13)),
            Ty::SmallCorridor => ("nesc", (-1, 0, 5, 7, 5)),
            Ty::SmallCorridorCrossing => ("nescsc", (-1, 0, 5, 7, 5)),
            Ty::SmallCorridorRightTurn => ("nescrt", (-1, 0, 5, 7, 5)),
            Ty::SmallCorridorLeftTurn => ("nesclt", (-1, 0, 5, 7, 5)),
            Ty::CorridorStairs => ("neccs", (-1, -7, 5, 14, 10)),
            Ty::CorridorTBalcony => ("nectb", (-3, 0, 9, 7, 9)),
            Ty::StalkRoom => ("necsr", (-5, -3, 13, 14, 13)),
        };
        let b = BoundingBox::orient(x, y, z, ox, oy, 0, w, h, dp, d);
        if !self.free(&b) {
            return None;
        }
        let kind = match ty {
            Ty::BridgeStraight => Kind::BridgeStraight,
            Ty::BridgeCrossing => Kind::BridgeCrossing,
            Ty::RoomCrossing => Kind::RoomCrossing,
            Ty::StairsRoom => Kind::StairsRoom,
            Ty::MonsterThrone => Kind::MonsterThrone { mob: false },
            Ty::CastleEntrance => Kind::CastleEntrance,
            Ty::SmallCorridor => Kind::SmallCorridor,
            Ty::SmallCorridorCrossing => Kind::SmallCorridorCrossing,
            Ty::SmallCorridorRightTurn => Kind::SmallCorridorRightTurn { chest: r.next_int_bound(3) == 0 },
            Ty::SmallCorridorLeftTurn => Kind::SmallCorridorLeftTurn { chest: r.next_int_bound(3) == 0 },
            Ty::CorridorStairs => Kind::CorridorStairs,
            Ty::CorridorTBalcony => Kind::CorridorTBalcony,
            Ty::StalkRoom => Kind::StalkRoom,
        };
        Some(FPiece::new(id, depth, b, d, kind))
    }
}

impl Piece for FPiece {
    fn base(&self) -> &PieceBase {
        &self.b
    }
    fn base_mut(&mut self) -> &mut PieceBase {
        &mut self.b
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn save(&self, t: &mut Compound) {
        match &self.kind {
            Kind::BridgeEndFiller { seed } => {
                t.insert("Seed", Tag::Int(*seed));
            }
            Kind::SmallCorridorLeftTurn { chest } | Kind::SmallCorridorRightTurn { chest } => {
                t.insert("Chest", Tag::Byte(*chest as i8));
            }
            Kind::MonsterThrone { mob } => {
                t.insert("Mob", Tag::Byte(*mob as i8));
            }
            _ => {}
        }
    }

    fn place(&mut self, w: &mut Region, _g: &Generator, r: &mut Random, cbb: &BoundingBox, _ref_pos: P) {
        match self.kind {
            Kind::BridgeCrossing => self.bridge_crossing(w, cbb, r),
            Kind::BridgeEndFiller { .. } => self.bridge_end_filler(w, cbb, r),
            Kind::BridgeStraight => self.bridge_straight(w, cbb, r),
            Kind::CorridorStairs => self.castle_corridor_stairs(w, cbb, r),
            Kind::CorridorTBalcony => self.castle_corridor_tbalcony(w, cbb, r),
            Kind::CastleEntrance => self.castle_entrance(w, cbb, r),
            Kind::SmallCorridorCrossing => self.castle_small_corridor_crossing(w, cbb, r),
            Kind::SmallCorridorLeftTurn { .. } => self.castle_small_corridor_left_turn(w, cbb, r),
            Kind::SmallCorridor => self.castle_small_corridor(w, cbb, r),
            Kind::SmallCorridorRightTurn { .. } => self.castle_small_corridor_right_turn(w, cbb, r),
            Kind::StalkRoom => self.castle_stalk_room(w, cbb, r),
            Kind::MonsterThrone { .. } => self.monster_throne(w, cbb, r),
            Kind::RoomCrossing => self.room_crossing(w, cbb, r),
            Kind::StairsRoom => self.stairs_room(w, cbb, r),
        }
    }
}

/// Each piece's `postProcess` (converted from vanilla with tools/j2r.py).
impl FPiece {
    fn bridge_crossing(&mut self, w: &mut Region, cbb: &BoundingBox, _r: &mut Random) {
        let b = self.b.clone();
        b.fill(w, cbb, 7, 3, 0, 11, 4, 18, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 3, 7, 18, 4, 11, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 8, 5, 0, 10, 7, 18, bs!("air"), bs!("air"), false);
        b.fill(w, cbb, 0, 5, 8, 18, 7, 10, bs!("air"), bs!("air"), false);
        b.fill(w, cbb, 7, 5, 0, 7, 5, 7, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 7, 5, 11, 7, 5, 18, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 11, 5, 0, 11, 5, 7, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 11, 5, 11, 11, 5, 18, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 5, 7, 7, 5, 7, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 11, 5, 7, 18, 5, 7, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 5, 11, 7, 5, 11, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 11, 5, 11, 18, 5, 11, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 7, 2, 0, 11, 2, 5, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 7, 2, 13, 11, 2, 18, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 7, 0, 0, 11, 1, 3, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 7, 0, 15, 11, 1, 18, bs!("nether_bricks"), bs!("nether_bricks"), false);

        for x in 7..=11 {
            for z in 0..=2 {
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, z, cbb);
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, 18 - z, cbb);
            }
        }

        b.fill(w, cbb, 0, 2, 7, 5, 2, 11, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 13, 2, 7, 18, 2, 11, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 0, 7, 3, 1, 11, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 15, 0, 7, 18, 1, 11, bs!("nether_bricks"), bs!("nether_bricks"), false);

        for x in 0..=2 {
            for z in 7..=11 {
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, z, cbb);
                b.fill_column_down(w, bs!("nether_bricks"), 18 - x, -1, z, cbb);
            }
        }
    }

    fn bridge_end_filler(&mut self, w: &mut Region, cbb: &BoundingBox, _r: &mut Random) {
        let b = self.b.clone();
        let Kind::BridgeEndFiller { seed } = self.kind else { return };
        let mut self_random = Random::legacy(seed as i64);

        for x in 0..=4 {
            for y in 3..=4 {
                let z = self_random.next_int_bound(8);
                b.fill(w, cbb, x, y, 0, x, y, z, bs!("nether_bricks"), bs!("nether_bricks"), false);
            }
        }

        let mut z = self_random.next_int_bound(8);
        b.fill(w, cbb, 0, 5, 0, 0, 5, z, bs!("nether_bricks"), bs!("nether_bricks"), false);
        z = self_random.next_int_bound(8);
        b.fill(w, cbb, 4, 5, 0, 4, 5, z, bs!("nether_bricks"), bs!("nether_bricks"), false);

        for x in 0..=4 {
            let zx = self_random.next_int_bound(5);
            b.fill(w, cbb, x, 2, 0, x, 2, zx, bs!("nether_bricks"), bs!("nether_bricks"), false);
        }

        for x in 0..=4 {
            for y in 0..=1 {
                let zx = self_random.next_int_bound(3);
                b.fill(w, cbb, x, y, 0, x, y, zx, bs!("nether_bricks"), bs!("nether_bricks"), false);
            }
        }
    }

    fn bridge_straight(&mut self, w: &mut Region, cbb: &BoundingBox, _r: &mut Random) {
        let b = self.b.clone();
        b.fill(w, cbb, 0, 3, 0, 4, 4, 18, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 1, 5, 0, 3, 7, 18, bs!("air"), bs!("air"), false);
        b.fill(w, cbb, 0, 5, 0, 0, 5, 18, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 4, 5, 0, 4, 5, 18, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 2, 0, 4, 2, 5, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 2, 13, 4, 2, 18, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 0, 0, 4, 1, 3, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 0, 15, 4, 1, 18, bs!("nether_bricks"), bs!("nether_bricks"), false);

        for x in 0..=4 {
            for z in 0..=2 {
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, z, cbb);
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, 18 - z, cbb);
            }
        }

        let ns_fence = bs!("nether_brick_fence[north=true,south=true]");
        let nse_fence = with_prop(ns_fence, "east", "true");
        let nsw_fence = with_prop(ns_fence, "west", "true");
        b.fill(w, cbb, 0, 1, 1, 0, 4, 1, nse_fence, nse_fence, false);
        b.fill(w, cbb, 0, 3, 4, 0, 4, 4, nse_fence, nse_fence, false);
        b.fill(w, cbb, 0, 3, 14, 0, 4, 14, nse_fence, nse_fence, false);
        b.fill(w, cbb, 0, 1, 17, 0, 4, 17, nse_fence, nse_fence, false);
        b.fill(w, cbb, 4, 1, 1, 4, 4, 1, nsw_fence, nsw_fence, false);
        b.fill(w, cbb, 4, 3, 4, 4, 4, 4, nsw_fence, nsw_fence, false);
        b.fill(w, cbb, 4, 3, 14, 4, 4, 14, nsw_fence, nsw_fence, false);
        b.fill(w, cbb, 4, 1, 17, 4, 4, 17, nsw_fence, nsw_fence, false);
    }

    fn castle_corridor_stairs(&mut self, w: &mut Region, cbb: &BoundingBox, _r: &mut Random) {
        let b = self.b.clone();
        let stairs = bs!("nether_brick_stairs[facing=south]");
        let ns_fence = bs!("nether_brick_fence[north=true,south=true]");

        for step in 0..=9 {
            let floor = (7 - step).max(1);
            let roof = (floor + 5).max(14 - step).min(13);
            let z = step;
            b.fill(w, cbb, 0, 0, z, 4, floor, z, bs!("nether_bricks"), bs!("nether_bricks"), false);
            b.fill(w, cbb, 1, floor + 1, z, 3, roof - 1, z, bs!("air"), bs!("air"), false);
            if step <= 6 {
                b.place(w, stairs, 1, floor + 1, z, cbb);
                b.place(w, stairs, 2, floor + 1, z, cbb);
                b.place(w, stairs, 3, floor + 1, z, cbb);
            }

            b.fill(w, cbb, 0, roof, z, 4, roof, z, bs!("nether_bricks"), bs!("nether_bricks"), false);
            b.fill(w, cbb, 0, floor + 1, z, 0, roof - 1, z, bs!("nether_bricks"), bs!("nether_bricks"), false);
            b.fill(w, cbb, 4, floor + 1, z, 4, roof - 1, z, bs!("nether_bricks"), bs!("nether_bricks"), false);
            if (step & 1) == 0 {
                b.fill(w, cbb, 0, floor + 2, z, 0, floor + 3, z, ns_fence, ns_fence, false);
                b.fill(w, cbb, 4, floor + 2, z, 4, floor + 3, z, ns_fence, ns_fence, false);
            }

            for x in 0..=4 {
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, z, cbb);
            }
        }
    }

    fn castle_corridor_tbalcony(&mut self, w: &mut Region, cbb: &BoundingBox, _r: &mut Random) {
        let b = self.b.clone();
        let ns_fence = bs!("nether_brick_fence[north=true,south=true]");
        let we_fence = bs!("nether_brick_fence[west=true,east=true]");
        b.fill(w, cbb, 0, 0, 0, 8, 1, 8, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 2, 0, 8, 5, 8, bs!("air"), bs!("air"), false);
        b.fill(w, cbb, 0, 6, 0, 8, 6, 5, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 2, 0, 2, 5, 0, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 6, 2, 0, 8, 5, 0, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 1, 3, 0, 1, 4, 0, we_fence, we_fence, false);
        b.fill(w, cbb, 7, 3, 0, 7, 4, 0, we_fence, we_fence, false);
        b.fill(w, cbb, 0, 2, 4, 8, 2, 8, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 1, 1, 4, 2, 2, 4, bs!("air"), bs!("air"), false);
        b.fill(w, cbb, 6, 1, 4, 7, 2, 4, bs!("air"), bs!("air"), false);
        b.fill(w, cbb, 1, 3, 8, 7, 3, 8, we_fence, we_fence, false);
        b.place(w, bs!("nether_brick_fence[east=true,south=true]"), 0, 3, 8, cbb);
        b.place(w, bs!("nether_brick_fence[west=true,south=true]"), 8, 3, 8, cbb);
        b.fill(w, cbb, 0, 3, 6, 0, 3, 7, ns_fence, ns_fence, false);
        b.fill(w, cbb, 8, 3, 6, 8, 3, 7, ns_fence, ns_fence, false);
        b.fill(w, cbb, 0, 3, 4, 0, 5, 5, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 8, 3, 4, 8, 5, 5, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 1, 3, 5, 2, 5, 5, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 6, 3, 5, 7, 5, 5, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 1, 4, 5, 1, 5, 5, we_fence, we_fence, false);
        b.fill(w, cbb, 7, 4, 5, 7, 5, 5, we_fence, we_fence, false);

        for z in 0..=5 {
            for x in 0..=8 {
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, z, cbb);
            }
        }
    }

    fn castle_entrance(&mut self, w: &mut Region, cbb: &BoundingBox, _r: &mut Random) {
        let b = self.b.clone();
        b.fill(w, cbb, 0, 3, 0, 12, 4, 12, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 5, 0, 12, 13, 12, bs!("air"), bs!("air"), false);
        b.fill(w, cbb, 0, 5, 0, 1, 12, 12, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 11, 5, 0, 12, 12, 12, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 2, 5, 11, 4, 12, 12, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 8, 5, 11, 10, 12, 12, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 5, 9, 11, 7, 12, 12, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 2, 5, 0, 4, 12, 1, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 8, 5, 0, 10, 12, 1, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 5, 9, 0, 7, 12, 1, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 2, 11, 2, 10, 12, 10, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 5, 8, 0, 7, 8, 0, bs!("nether_brick_fence"), bs!("nether_brick_fence"), false);
        let we_fence = bs!("nether_brick_fence[west=true,east=true]");
        let ns_fence = bs!("nether_brick_fence[north=true,south=true]");

        for i in (1..=11).step_by(2) {
            b.fill(w, cbb, i, 10, 0, i, 11, 0, we_fence, we_fence, false);
            b.fill(w, cbb, i, 10, 12, i, 11, 12, we_fence, we_fence, false);
            b.fill(w, cbb, 0, 10, i, 0, 11, i, ns_fence, ns_fence, false);
            b.fill(w, cbb, 12, 10, i, 12, 11, i, ns_fence, ns_fence, false);
            b.place(w, bs!("nether_bricks"), i, 13, 0, cbb);
            b.place(w, bs!("nether_bricks"), i, 13, 12, cbb);
            b.place(w, bs!("nether_bricks"), 0, 13, i, cbb);
            b.place(w, bs!("nether_bricks"), 12, 13, i, cbb);
            if i != 11 {
                b.place(w, we_fence, i + 1, 13, 0, cbb);
                b.place(w, we_fence, i + 1, 13, 12, cbb);
                b.place(w, ns_fence, 0, 13, i + 1, cbb);
                b.place(w, ns_fence, 12, 13, i + 1, cbb);
            }
        }

        b.place(w, bs!("nether_brick_fence[north=true,east=true]"), 0, 13, 0, cbb);
        b.place(w, bs!("nether_brick_fence[south=true,east=true]"), 0, 13, 12, cbb);
        b.place(w, bs!("nether_brick_fence[south=true,west=true]"), 12, 13, 12, cbb);
        b.place(w, bs!("nether_brick_fence[north=true,west=true]"), 12, 13, 0, cbb);

        for z in (3..=9).step_by(2) {
            b.fill(w, cbb, 1, 7, z, 1, 8, z, with_prop(ns_fence, "west", "true"), with_prop(ns_fence, "west", "true"), false);
            b.fill(w, cbb, 11, 7, z, 11, 8, z, with_prop(ns_fence, "east", "true"), with_prop(ns_fence, "east", "true"), false);
        }

        b.fill(w, cbb, 4, 2, 0, 8, 2, 12, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 2, 4, 12, 2, 8, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 4, 0, 0, 8, 1, 3, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 4, 0, 9, 8, 1, 12, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 0, 4, 3, 1, 8, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 9, 0, 4, 12, 1, 8, bs!("nether_bricks"), bs!("nether_bricks"), false);

        for x in 4..=8 {
            for z in 0..=2 {
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, z, cbb);
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, 12 - z, cbb);
            }
        }

        for x in 0..=2 {
            for z in 4..=8 {
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, z, cbb);
                b.fill_column_down(w, bs!("nether_bricks"), 12 - x, -1, z, cbb);
            }
        }

        b.fill(w, cbb, 5, 5, 5, 7, 5, 7, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 6, 1, 6, 6, 4, 6, bs!("air"), bs!("air"), false);
        b.place(w, bs!("nether_bricks"), 6, 0, 6, cbb);
        b.place(w, bs!("lava"), 6, 5, 6, cbb);
        // vanilla schedules the lava tick again here; placing it already did (one tick per
        // position and fluid)
    }

    fn castle_small_corridor_crossing(&mut self, w: &mut Region, cbb: &BoundingBox, _r: &mut Random) {
        let b = self.b.clone();
        b.fill(w, cbb, 0, 0, 0, 4, 1, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 2, 0, 4, 5, 4, bs!("air"), bs!("air"), false);
        b.fill(w, cbb, 0, 2, 0, 0, 5, 0, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 4, 2, 0, 4, 5, 0, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 2, 4, 0, 5, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 4, 2, 4, 4, 5, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 6, 0, 4, 6, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);

        for x in 0..=4 {
            for z in 0..=4 {
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, z, cbb);
            }
        }
    }

    fn castle_small_corridor_left_turn(&mut self, w: &mut Region, cbb: &BoundingBox, r: &mut Random) {
        let b = self.b.clone();
        b.fill(w, cbb, 0, 0, 0, 4, 1, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 2, 0, 4, 5, 4, bs!("air"), bs!("air"), false);
        let we_fence = bs!("nether_brick_fence[west=true,east=true]");
        let ns_fence = bs!("nether_brick_fence[north=true,south=true]");
        b.fill(w, cbb, 4, 2, 0, 4, 5, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 4, 3, 1, 4, 4, 1, ns_fence, ns_fence, false);
        b.fill(w, cbb, 4, 3, 3, 4, 4, 3, ns_fence, ns_fence, false);
        b.fill(w, cbb, 0, 2, 0, 0, 5, 0, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 2, 4, 3, 5, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 1, 3, 4, 1, 4, 4, we_fence, we_fence, false);
        b.fill(w, cbb, 3, 3, 4, 3, 4, 4, we_fence, we_fence, false);
        if matches!(self.kind, Kind::SmallCorridorLeftTurn { chest: true }) && cbb.is_inside(b.world_pos(3, 2, 3)) {
            self.kind = Kind::SmallCorridorLeftTurn { chest: false };
            b.create_chest(w, cbb, r, 3, 2, 3, "minecraft:chests/nether_bridge");
        }

        b.fill(w, cbb, 0, 6, 0, 4, 6, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);

        for x in 0..=4 {
            for z in 0..=4 {
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, z, cbb);
            }
        }
    }

    fn castle_small_corridor(&mut self, w: &mut Region, cbb: &BoundingBox, _r: &mut Random) {
        let b = self.b.clone();
        b.fill(w, cbb, 0, 0, 0, 4, 1, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 2, 0, 4, 5, 4, bs!("air"), bs!("air"), false);
        let ns_fence = bs!("nether_brick_fence[north=true,south=true]");
        b.fill(w, cbb, 0, 2, 0, 0, 5, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 4, 2, 0, 4, 5, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 3, 1, 0, 4, 1, ns_fence, ns_fence, false);
        b.fill(w, cbb, 0, 3, 3, 0, 4, 3, ns_fence, ns_fence, false);
        b.fill(w, cbb, 4, 3, 1, 4, 4, 1, ns_fence, ns_fence, false);
        b.fill(w, cbb, 4, 3, 3, 4, 4, 3, ns_fence, ns_fence, false);
        b.fill(w, cbb, 0, 6, 0, 4, 6, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);

        for x in 0..=4 {
            for z in 0..=4 {
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, z, cbb);
            }
        }
    }

    fn castle_small_corridor_right_turn(&mut self, w: &mut Region, cbb: &BoundingBox, r: &mut Random) {
        let b = self.b.clone();
        b.fill(w, cbb, 0, 0, 0, 4, 1, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 2, 0, 4, 5, 4, bs!("air"), bs!("air"), false);
        let we_fence = bs!("nether_brick_fence[west=true,east=true]");
        let ns_fence = bs!("nether_brick_fence[north=true,south=true]");
        b.fill(w, cbb, 0, 2, 0, 0, 5, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 3, 1, 0, 4, 1, ns_fence, ns_fence, false);
        b.fill(w, cbb, 0, 3, 3, 0, 4, 3, ns_fence, ns_fence, false);
        b.fill(w, cbb, 4, 2, 0, 4, 5, 0, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 1, 2, 4, 4, 5, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 1, 3, 4, 1, 4, 4, we_fence, we_fence, false);
        b.fill(w, cbb, 3, 3, 4, 3, 4, 4, we_fence, we_fence, false);
        if matches!(self.kind, Kind::SmallCorridorRightTurn { chest: true }) && cbb.is_inside(b.world_pos(1, 2, 3)) {
            self.kind = Kind::SmallCorridorRightTurn { chest: false };
            b.create_chest(w, cbb, r, 1, 2, 3, "minecraft:chests/nether_bridge");
        }

        b.fill(w, cbb, 0, 6, 0, 4, 6, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);

        for x in 0..=4 {
            for z in 0..=4 {
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, z, cbb);
            }
        }
    }

    fn castle_stalk_room(&mut self, w: &mut Region, cbb: &BoundingBox, _r: &mut Random) {
        let b = self.b.clone();
        b.fill(w, cbb, 0, 3, 0, 12, 4, 12, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 5, 0, 12, 13, 12, bs!("air"), bs!("air"), false);
        b.fill(w, cbb, 0, 5, 0, 1, 12, 12, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 11, 5, 0, 12, 12, 12, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 2, 5, 11, 4, 12, 12, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 8, 5, 11, 10, 12, 12, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 5, 9, 11, 7, 12, 12, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 2, 5, 0, 4, 12, 1, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 8, 5, 0, 10, 12, 1, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 5, 9, 0, 7, 12, 1, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 2, 11, 2, 10, 12, 10, bs!("nether_bricks"), bs!("nether_bricks"), false);
        let we_fence = bs!("nether_brick_fence[west=true,east=true]");
        let ns_fence = bs!("nether_brick_fence[north=true,south=true]");
        let nsw_fence = with_prop(ns_fence, "west", "true");
        let nse_fence = with_prop(ns_fence, "east", "true");

        for i in (1..=11).step_by(2) {
            b.fill(w, cbb, i, 10, 0, i, 11, 0, we_fence, we_fence, false);
            b.fill(w, cbb, i, 10, 12, i, 11, 12, we_fence, we_fence, false);
            b.fill(w, cbb, 0, 10, i, 0, 11, i, ns_fence, ns_fence, false);
            b.fill(w, cbb, 12, 10, i, 12, 11, i, ns_fence, ns_fence, false);
            b.place(w, bs!("nether_bricks"), i, 13, 0, cbb);
            b.place(w, bs!("nether_bricks"), i, 13, 12, cbb);
            b.place(w, bs!("nether_bricks"), 0, 13, i, cbb);
            b.place(w, bs!("nether_bricks"), 12, 13, i, cbb);
            if i != 11 {
                b.place(w, we_fence, i + 1, 13, 0, cbb);
                b.place(w, we_fence, i + 1, 13, 12, cbb);
                b.place(w, ns_fence, 0, 13, i + 1, cbb);
                b.place(w, ns_fence, 12, 13, i + 1, cbb);
            }
        }

        b.place(w, bs!("nether_brick_fence[north=true,east=true]"), 0, 13, 0, cbb);
        b.place(w, bs!("nether_brick_fence[south=true,east=true]"), 0, 13, 12, cbb);
        b.place(w, bs!("nether_brick_fence[south=true,west=true]"), 12, 13, 12, cbb);
        b.place(w, bs!("nether_brick_fence[north=true,west=true]"), 12, 13, 0, cbb);

        for z in (3..=9).step_by(2) {
            b.fill(w, cbb, 1, 7, z, 1, 8, z, nsw_fence, nsw_fence, false);
            b.fill(w, cbb, 11, 7, z, 11, 8, z, nse_fence, nse_fence, false);
        }

        let stairs = bs!("nether_brick_stairs[facing=north]");

        for i in 0..=6 {
            let z = i + 4;

            for x in 5..=7 {
                b.place(w, stairs, x, 5 + i, z, cbb);
            }

            if z >= 5 && z <= 8 {
                b.fill(w, cbb, 5, 5, z, 7, i + 4, z, bs!("nether_bricks"), bs!("nether_bricks"), false);
            } else if z >= 9 && z <= 10 {
                b.fill(w, cbb, 5, 8, z, 7, i + 4, z, bs!("nether_bricks"), bs!("nether_bricks"), false);
            }

            if i >= 1 {
                b.fill(w, cbb, 5, 6 + i, z, 7, 9 + i, z, bs!("air"), bs!("air"), false);
            }
        }

        for x in 5..=7 {
            b.place(w, stairs, x, 12, 11, cbb);
        }

        b.fill(w, cbb, 5, 6, 7, 5, 7, 7, nse_fence, nse_fence, false);
        b.fill(w, cbb, 7, 6, 7, 7, 7, 7, nsw_fence, nsw_fence, false);
        b.fill(w, cbb, 5, 13, 12, 7, 13, 12, bs!("air"), bs!("air"), false);
        b.fill(w, cbb, 2, 5, 2, 3, 5, 3, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 2, 5, 9, 3, 5, 10, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 2, 5, 4, 2, 5, 8, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 9, 5, 2, 10, 5, 3, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 9, 5, 9, 10, 5, 10, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 10, 5, 4, 10, 5, 8, bs!("nether_bricks"), bs!("nether_bricks"), false);
        let east_stairs = with_prop(stairs, "facing", "east");
        let west_stairs = with_prop(stairs, "facing", "west");
        b.place(w, west_stairs, 4, 5, 2, cbb);
        b.place(w, west_stairs, 4, 5, 3, cbb);
        b.place(w, west_stairs, 4, 5, 9, cbb);
        b.place(w, west_stairs, 4, 5, 10, cbb);
        b.place(w, east_stairs, 8, 5, 2, cbb);
        b.place(w, east_stairs, 8, 5, 3, cbb);
        b.place(w, east_stairs, 8, 5, 9, cbb);
        b.place(w, east_stairs, 8, 5, 10, cbb);
        b.fill(w, cbb, 3, 4, 4, 4, 4, 8, bs!("soul_sand"), bs!("soul_sand"), false);
        b.fill(w, cbb, 8, 4, 4, 9, 4, 8, bs!("soul_sand"), bs!("soul_sand"), false);
        b.fill(w, cbb, 3, 5, 4, 4, 5, 8, bs!("nether_wart"), bs!("nether_wart"), false);
        b.fill(w, cbb, 8, 5, 4, 9, 5, 8, bs!("nether_wart"), bs!("nether_wart"), false);
        b.fill(w, cbb, 4, 2, 0, 8, 2, 12, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 2, 4, 12, 2, 8, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 4, 0, 0, 8, 1, 3, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 4, 0, 9, 8, 1, 12, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 0, 4, 3, 1, 8, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 9, 0, 4, 12, 1, 8, bs!("nether_bricks"), bs!("nether_bricks"), false);

        for x in 4..=8 {
            for z in 0..=2 {
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, z, cbb);
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, 12 - z, cbb);
            }
        }

        for x in 0..=2 {
            for z in 4..=8 {
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, z, cbb);
                b.fill_column_down(w, bs!("nether_bricks"), 12 - x, -1, z, cbb);
            }
        }
    }

    fn monster_throne(&mut self, w: &mut Region, cbb: &BoundingBox, _r: &mut Random) {
        let b = self.b.clone();
        b.fill(w, cbb, 0, 2, 0, 6, 7, 7, bs!("air"), bs!("air"), false);
        b.fill(w, cbb, 1, 0, 0, 5, 1, 7, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 1, 2, 1, 5, 2, 7, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 1, 3, 2, 5, 3, 7, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 1, 4, 3, 5, 4, 7, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 1, 2, 0, 1, 4, 2, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 5, 2, 0, 5, 4, 2, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 1, 5, 2, 1, 5, 3, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 5, 5, 2, 5, 5, 3, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 5, 3, 0, 5, 8, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 6, 5, 3, 6, 5, 8, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 1, 5, 8, 5, 5, 8, bs!("nether_bricks"), bs!("nether_bricks"), false);
        let we_fence = bs!("nether_brick_fence[west=true,east=true]");
        let ns_fence = bs!("nether_brick_fence[north=true,south=true]");
        b.place(w, bs!("nether_brick_fence[west=true]"), 1, 6, 3, cbb);
        b.place(w, bs!("nether_brick_fence[east=true]"), 5, 6, 3, cbb);
        b.place(w, bs!("nether_brick_fence[east=true,north=true]"), 0, 6, 3, cbb);
        b.place(w, bs!("nether_brick_fence[west=true,north=true]"), 6, 6, 3, cbb);
        b.fill(w, cbb, 0, 6, 4, 0, 6, 7, ns_fence, ns_fence, false);
        b.fill(w, cbb, 6, 6, 4, 6, 6, 7, ns_fence, ns_fence, false);
        b.place(w, bs!("nether_brick_fence[east=true,south=true]"), 0, 6, 8, cbb);
        b.place(w, bs!("nether_brick_fence[west=true,south=true]"), 6, 6, 8, cbb);
        b.fill(w, cbb, 1, 6, 8, 5, 6, 8, we_fence, we_fence, false);
        b.place(w, bs!("nether_brick_fence[east=true]"), 1, 7, 8, cbb);
        b.fill(w, cbb, 2, 7, 8, 4, 7, 8, we_fence, we_fence, false);
        b.place(w, bs!("nether_brick_fence[west=true]"), 5, 7, 8, cbb);
        b.place(w, bs!("nether_brick_fence[east=true]"), 2, 8, 8, cbb);
        b.place(w, we_fence, 3, 8, 8, cbb);
        b.place(w, bs!("nether_brick_fence[west=true]"), 4, 8, 8, cbb);
        if matches!(self.kind, Kind::MonsterThrone { mob: false }) {
            let pos = b.world_pos(3, 5, 5);
            if cbb.is_inside(pos) {
                self.kind = Kind::MonsterThrone { mob: true };
                w.set2(pos, bs!("spawner"));
                if w.has_block_entity_at(pos) {
                    w.set_block_entity(pos, crate::world::worldgen::feature::misc::spawner_nbt("minecraft:blaze"));
                }
            }
        }

        for x in 0..=6 {
            for z in 0..=6 {
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, z, cbb);
            }
        }
    }

    fn room_crossing(&mut self, w: &mut Region, cbb: &BoundingBox, _r: &mut Random) {
        let b = self.b.clone();
        b.fill(w, cbb, 0, 0, 0, 6, 1, 6, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 2, 0, 6, 7, 6, bs!("air"), bs!("air"), false);
        b.fill(w, cbb, 0, 2, 0, 1, 6, 0, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 2, 6, 1, 6, 6, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 5, 2, 0, 6, 6, 0, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 5, 2, 6, 6, 6, 6, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 2, 0, 0, 6, 1, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 2, 5, 0, 6, 6, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 6, 2, 0, 6, 6, 1, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 6, 2, 5, 6, 6, 6, bs!("nether_bricks"), bs!("nether_bricks"), false);
        let we_fence = bs!("nether_brick_fence[west=true,east=true]");
        let ns_fence = bs!("nether_brick_fence[north=true,south=true]");
        b.fill(w, cbb, 2, 6, 0, 4, 6, 0, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 2, 5, 0, 4, 5, 0, we_fence, we_fence, false);
        b.fill(w, cbb, 2, 6, 6, 4, 6, 6, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 2, 5, 6, 4, 5, 6, we_fence, we_fence, false);
        b.fill(w, cbb, 0, 6, 2, 0, 6, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 5, 2, 0, 5, 4, ns_fence, ns_fence, false);
        b.fill(w, cbb, 6, 6, 2, 6, 6, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 6, 5, 2, 6, 5, 4, ns_fence, ns_fence, false);

        for x in 0..=6 {
            for z in 0..=6 {
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, z, cbb);
            }
        }
    }

    fn stairs_room(&mut self, w: &mut Region, cbb: &BoundingBox, _r: &mut Random) {
        let b = self.b.clone();
        b.fill(w, cbb, 0, 0, 0, 6, 1, 6, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 2, 0, 6, 10, 6, bs!("air"), bs!("air"), false);
        b.fill(w, cbb, 0, 2, 0, 1, 8, 0, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 5, 2, 0, 6, 8, 0, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 0, 2, 1, 0, 8, 6, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 6, 2, 1, 6, 8, 6, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 1, 2, 6, 5, 8, 6, bs!("nether_bricks"), bs!("nether_bricks"), false);
        let we_fence = bs!("nether_brick_fence[west=true,east=true]");
        let ns_fence = bs!("nether_brick_fence[north=true,south=true]");
        b.fill(w, cbb, 0, 3, 2, 0, 5, 4, ns_fence, ns_fence, false);
        b.fill(w, cbb, 6, 3, 2, 6, 5, 2, ns_fence, ns_fence, false);
        b.fill(w, cbb, 6, 3, 4, 6, 5, 4, ns_fence, ns_fence, false);
        b.place(w, bs!("nether_bricks"), 5, 2, 5, cbb);
        b.fill(w, cbb, 4, 2, 5, 4, 3, 5, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 3, 2, 5, 3, 4, 5, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 2, 2, 5, 2, 5, 5, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 1, 2, 5, 1, 6, 5, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 1, 7, 1, 5, 7, 4, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 6, 8, 2, 6, 8, 4, bs!("air"), bs!("air"), false);
        b.fill(w, cbb, 2, 6, 0, 4, 8, 0, bs!("nether_bricks"), bs!("nether_bricks"), false);
        b.fill(w, cbb, 2, 5, 0, 4, 5, 0, we_fence, we_fence, false);

        for x in 0..=6 {
            for z in 0..=6 {
                b.fill_column_down(w, bs!("nether_bricks"), x, -1, z, cbb);
            }
        }
    }
}

/// The piece as it was saved.
pub fn read(id: &str, c: &Compound) -> Option<Box<dyn Piece>> {
    let chest = c.bool("Chest");
    let (name, kind) = match id {
        "nebcr" | "nestart" => ("nebcr", Kind::BridgeCrossing),
        "nebef" => ("nebef", Kind::BridgeEndFiller { seed: c.int("Seed").unwrap_or(0) as i32 }),
        "nebs" => ("nebs", Kind::BridgeStraight),
        "neccs" => ("neccs", Kind::CorridorStairs),
        "nectb" => ("nectb", Kind::CorridorTBalcony),
        "nece" => ("nece", Kind::CastleEntrance),
        "nescsc" => ("nescsc", Kind::SmallCorridorCrossing),
        "nesclt" => ("nesclt", Kind::SmallCorridorLeftTurn { chest }),
        "nesc" => ("nesc", Kind::SmallCorridor),
        "nescrt" => ("nescrt", Kind::SmallCorridorRightTurn { chest }),
        "necsr" => ("necsr", Kind::StalkRoom),
        "nemt" => ("nemt", Kind::MonsterThrone { mob: c.bool("Mob") }),
        "nerc" => ("nerc", Kind::RoomCrossing),
        "nesr" => ("nesr", Kind::StairsRoom),
        _ => return None,
    };
    let b = PieceBase::read(name, c)?;
    b.orientation()?;
    Some(Box::new(FPiece { b, kind }))
}
