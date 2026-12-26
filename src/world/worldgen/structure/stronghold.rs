//! Strongholds (`StrongholdStructure`, `StrongholdPieces`): a spiral staircase down to a
//! five-way crossing, then corridors, rooms, libraries and prisons picked by weight until the
//! portal room is placed (vanilla retries the whole layout with a new seed until it is).

use super::piece::{PieceBase, bs};
use super::{BoundingBox, Gc, Piece};
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::feature::level::{Dir, P, Region};
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::terrain::Generator;

/// `StrongholdPiece.SmallDoorType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Door {
    Opening,
    WoodDoor,
    Grates,
    IronDoor,
}

impl Door {
    fn name(self) -> &'static str {
        ["OPENING", "WOOD_DOOR", "GRATES", "IRON_DOOR"][self as usize]
    }

    /// `randomSmallDoor`.
    fn random(r: &mut Random) -> Door {
        match r.next_int_bound(5) {
            2 => Door::WoodDoor,
            3 => Door::Grates,
            4 => Door::IronDoor,
            _ => Door::Opening,
        }
    }
}

/// The pieces picked by weight (`STRONGHOLD_PIECE_WEIGHTS` order).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ty {
    Straight,
    PrisonHall,
    LeftTurn,
    RightTurn,
    RoomCrossing,
    StraightStairsDown,
    StairsDown,
    FiveCrossing,
    ChestCorridor,
    Library,
    PortalRoom,
}

/// (piece, weight, most placements; 0 = no limit).
const WEIGHTS: [(Ty, i32, i32); 11] = [
    (Ty::Straight, 40, 0),
    (Ty::PrisonHall, 5, 5),
    (Ty::LeftTurn, 20, 0),
    (Ty::RightTurn, 20, 0),
    (Ty::RoomCrossing, 10, 6),
    (Ty::StraightStairsDown, 5, 5),
    (Ty::StairsDown, 5, 5),
    (Ty::FiveCrossing, 5, 4),
    (Ty::ChestCorridor, 5, 4),
    (Ty::Library, 10, 2),
    (Ty::PortalRoom, 20, 1),
];

#[derive(Clone, Debug)]
enum Kind {
    ChestCorridor {
        chest: bool,
    },
    Filler {
        steps: i32,
    },
    FiveCrossing {
        left_low: bool,
        left_high: bool,
        right_low: bool,
        right_high: bool,
    },
    LeftTurn,
    RightTurn,
    Library {
        tall: bool,
    },
    PortalRoom {
        mob: bool,
    },
    PrisonHall,
    RoomCrossing {
        ty: i32,
    },
    /// Also the start piece (`source`).
    StairsDown {
        source: bool,
    },
    Straight {
        left: bool,
        right: bool,
    },
    StraightStairsDown,
}

pub struct SPiece {
    b: PieceBase,
    door: Door,
    kind: Kind,
}

impl SPiece {
    fn new(ty: &'static str, depth: i32, bb: BoundingBox, d: Dir, door: Door, kind: Kind) -> SPiece {
        let mut b = PieceBase::new(ty, depth, bb);
        b.set_orientation(Some(d));
        SPiece { b, door, kind }
    }
}

pub fn generate(gc: &mut Gc) -> Option<Vec<Box<dyn Piece>>> {
    let (cx, cz) = (gc.cx, gc.cz);
    if !gc.is_valid_biome(P::new(cx * 16, 0, cz * 16)) {
        return None;
    }
    let sea_level = gc.g.settings.sea_level;
    let min_y = gc.g.settings.own_min_y;
    let mut tries = 0i64;
    loop {
        gc.random.set_large_feature_seed(gc.seed.wrapping_add(tries), cx, cz);
        tries += 1;
        let r = &mut gc.random;
        let d = Dir::random_horizontal(r);
        let start =
            SPiece::new("shstart", 0, PieceBase::make_bb(cx * 16 + 2, 64, cz * 16 + 2, d, 5, 11, 5), d, Door::Opening, Kind::StairsDown { source: true });
        let mut s = Layout {
            start_x: start.b.bb.min_x,
            start_z: start.b.bb.min_z,
            pieces: vec![start],
            pending: Vec::new(),
            current: (0..WEIGHTS.len()).collect(),
            count: [0; 11],
            imposed: None,
            total_weight: 0,
            previous: None,
            portal_room: false,
        };
        s.add_children(0, r);
        while !s.pending.is_empty() {
            let i = r.next_int_bound(s.pending.len() as i32) as usize;
            let p = s.pending.remove(i);
            s.add_children(p, r);
        }
        // StructurePiecesBuilder.moveBelowSeaLevel(seaLevel, minY, random, 10)
        let bb = BoundingBox::encapsulating(s.pieces.iter().map(|p| p.b.bb)).unwrap();
        let max_y = sea_level - 10;
        let mut y1 = bb.y_span() + min_y + 1;
        if y1 < max_y {
            y1 += r.next_int_bound(max_y - y1);
        }
        let dy = y1 - bb.max_y;
        for p in s.pieces.iter_mut() {
            p.b.bb.move_by(0, dy, 0);
        }
        if s.portal_room {
            return Some(s.pieces.into_iter().map(|p| Box::new(p) as Box<dyn Piece>).collect());
        }
    }
}

/// `StrongholdPieces`' static layout state plus the builder's pieces.
struct Layout {
    pieces: Vec<SPiece>,
    pending: Vec<usize>,
    start_x: i32,
    start_z: i32,
    /// `currentPieces`: indices into `WEIGHTS`.
    current: Vec<usize>,
    count: [i32; 11],
    imposed: Option<Ty>,
    total_weight: i32,
    previous: Option<usize>,
    portal_room: bool,
}

fn is_ok_box(b: &BoundingBox) -> bool {
    b.min_y > 10
}

impl Layout {
    fn collision(&self, b: &BoundingBox) -> Option<usize> {
        self.pieces.iter().position(|p| p.b.bb.intersects(b))
    }

    fn free(&self, b: &BoundingBox) -> bool {
        is_ok_box(b) && self.collision(b).is_none()
    }

    fn add_children(&mut self, i: usize, r: &mut Random) {
        let (bb, o, depth, kind) = {
            let p = &self.pieces[i];
            (p.b.bb, p.b.orientation().unwrap(), p.b.gen_depth, p.kind.clone())
        };
        let src = Src { bb, o, depth };
        match kind {
            Kind::ChestCorridor { .. } | Kind::PrisonHall | Kind::StraightStairsDown => self.forward(&src, r, 1, 1),
            Kind::Filler { .. } => {}
            Kind::FiveCrossing { left_low, left_high, right_low, right_high } => {
                let (mut a, mut b) = (3, 5);
                if matches!(o, Dir::West | Dir::North) {
                    a = 8 - a;
                    b = 8 - b;
                }
                self.forward(&src, r, 5, 1);
                if left_low {
                    self.left(&src, r, a, 1);
                }
                if left_high {
                    self.left(&src, r, b, 7);
                }
                if right_low {
                    self.right(&src, r, a, 1);
                }
                if right_high {
                    self.right(&src, r, b, 7);
                }
            }
            Kind::LeftTurn => {
                if o != Dir::North && o != Dir::East {
                    self.right(&src, r, 1, 1)
                } else {
                    self.left(&src, r, 1, 1)
                }
            }
            Kind::RightTurn => {
                if o != Dir::North && o != Dir::East {
                    self.left(&src, r, 1, 1)
                } else {
                    self.right(&src, r, 1, 1)
                }
            }
            Kind::Library { .. } => {}
            Kind::PortalRoom { .. } => self.portal_room = true,
            Kind::RoomCrossing { .. } => {
                self.forward(&src, r, 4, 1);
                self.left(&src, r, 1, 4);
                self.right(&src, r, 1, 4);
            }
            Kind::StairsDown { source } => {
                if source {
                    self.imposed = Some(Ty::FiveCrossing);
                }
                self.forward(&src, r, 1, 1);
            }
            Kind::Straight { left, right } => {
                self.forward(&src, r, 1, 1);
                if left {
                    self.left(&src, r, 1, 2);
                }
                if right {
                    self.right(&src, r, 1, 2);
                }
            }
        }
    }

    /// `generateSmallDoorChildForward`.
    fn forward(&mut self, s: &Src, r: &mut Random, x_off: i32, y_off: i32) {
        let b = &s.bb;
        let (x, z) = match s.o {
            Dir::North => (b.min_x + x_off, b.min_z - 1),
            Dir::South => (b.min_x + x_off, b.max_z + 1),
            Dir::West => (b.min_x - 1, b.min_z + x_off),
            _ => (b.max_x + 1, b.min_z + x_off),
        };
        self.add_piece(r, x, b.min_y + y_off, z, s.o, s.depth);
    }

    /// `generateSmallDoorChildLeft`.
    fn left(&mut self, s: &Src, r: &mut Random, y_off: i32, z_off: i32) {
        let b = &s.bb;
        match s.o {
            Dir::North | Dir::South => self.add_piece(r, b.min_x - 1, b.min_y + y_off, b.min_z + z_off, Dir::West, s.depth),
            _ => self.add_piece(r, b.min_x + z_off, b.min_y + y_off, b.min_z - 1, Dir::North, s.depth),
        }
    }

    /// `generateSmallDoorChildRight`.
    fn right(&mut self, s: &Src, r: &mut Random, y_off: i32, z_off: i32) {
        let b = &s.bb;
        match s.o {
            Dir::North | Dir::South => self.add_piece(r, b.max_x + 1, b.min_y + y_off, b.min_z + z_off, Dir::East, s.depth),
            _ => self.add_piece(r, b.min_x + z_off, b.min_y + y_off, b.max_z + 1, Dir::South, s.depth),
        }
    }

    /// `generateAndAddPiece`.
    fn add_piece(&mut self, r: &mut Random, x: i32, y: i32, z: i32, d: Dir, depth: i32) {
        if depth > 50 {
            return;
        }
        if (x - self.start_x).abs() <= 112 && (z - self.start_z).abs() <= 112 {
            if let Some(p) = self.from_small_door(r, x, y, z, d, depth + 1) {
                self.pieces.push(p);
                self.pending.push(self.pieces.len() - 1);
            }
        }
    }

    fn do_place(&self, w: usize, depth: i32) -> bool {
        let (ty, _, max) = WEIGHTS[w];
        let base = max == 0 || self.count[w] < max;
        match ty {
            Ty::Library => base && depth > 4,
            Ty::PortalRoom => base && depth > 5,
            _ => base,
        }
    }

    /// `generatePieceFromSmallDoor`.
    fn from_small_door(&mut self, r: &mut Random, x: i32, y: i32, z: i32, d: Dir, depth: i32) -> Option<SPiece> {
        // updatePieceWeight
        let mut any = false;
        self.total_weight = 0;
        for &w in &self.current {
            let (_, weight, max) = WEIGHTS[w];
            if max > 0 && self.count[w] < max {
                any = true;
            }
            self.total_weight += weight;
        }
        if !any {
            return None;
        }
        if let Some(ty) = self.imposed.take() {
            if let Some(p) = self.create(ty, r, x, y, z, d, depth) {
                return Some(p);
            }
        }
        for _ in 0..5 {
            let mut sel = r.next_int_bound(self.total_weight);
            let mut i = 0;
            while i < self.current.len() {
                let w = self.current[i];
                sel -= WEIGHTS[w].1;
                if sel < 0 {
                    if !self.do_place(w, depth) || self.previous == Some(w) {
                        break;
                    }
                    if let Some(p) = self.create(WEIGHTS[w].0, r, x, y, z, d, depth) {
                        self.count[w] += 1;
                        self.previous = Some(w);
                        let max = WEIGHTS[w].2;
                        if !(max == 0 || self.count[w] < max) {
                            self.current.remove(i);
                        }
                        return Some(p);
                    }
                }
                i += 1;
            }
        }
        // FillerCorridor.findPieceBox
        let b = BoundingBox::orient(x, y, z, -1, -1, 0, 5, 5, 4, d);
        let c = self.collision(&b)?;
        let cb = self.pieces[c].b.bb;
        if cb.min_y != b.min_y {
            return None;
        }
        for len in (1..=2).rev() {
            if !cb.intersects(&BoundingBox::orient(x, y, z, -1, -1, 0, 5, 5, len, d)) {
                let b = BoundingBox::orient(x, y, z, -1, -1, 0, 5, 5, len + 1, d);
                if b.min_y <= 1 {
                    return None;
                }
                let steps = if matches!(d, Dir::North | Dir::South) { b.z_span() } else { b.x_span() };
                return Some(SPiece::new("shfc", depth, b, d, Door::Opening, Kind::Filler { steps }));
            }
        }
        None
    }

    /// `findAndCreatePieceFactory`: each piece's `createPiece`.
    #[allow(clippy::too_many_arguments)]
    fn create(&self, ty: Ty, r: &mut Random, x: i32, y: i32, z: i32, d: Dir, depth: i32) -> Option<SPiece> {
        let orient = |ox, oy, w, h, dp| BoundingBox::orient(x, y, z, ox, oy, 0, w, h, dp, d);
        let piece = |id, b, r: &mut Random, kind: fn(&mut Random, &BoundingBox) -> Kind| {
            let door = Door::random(r);
            let kind = kind(r, &b);
            SPiece::new(id, depth, b, d, door, kind)
        };
        Some(match ty {
            Ty::Straight => {
                let b = orient(-1, -1, 5, 5, 7);
                if !self.free(&b) {
                    return None;
                }
                piece("shs", b, r, |r, _| {
                    let left = r.next_int_bound(2) == 0;
                    Kind::Straight { left, right: r.next_int_bound(2) == 0 }
                })
            }
            Ty::PrisonHall => {
                let b = orient(-1, -1, 9, 5, 11);
                if !self.free(&b) {
                    return None;
                }
                piece("shph", b, r, |_, _| Kind::PrisonHall)
            }
            Ty::LeftTurn | Ty::RightTurn => {
                let b = orient(-1, -1, 5, 5, 5);
                if !self.free(&b) {
                    return None;
                }
                if ty == Ty::LeftTurn { piece("shlt", b, r, |_, _| Kind::LeftTurn) } else { piece("shrt", b, r, |_, _| Kind::RightTurn) }
            }
            Ty::RoomCrossing => {
                let b = orient(-4, -1, 11, 7, 11);
                if !self.free(&b) {
                    return None;
                }
                piece("shrc", b, r, |r, _| Kind::RoomCrossing { ty: r.next_int_bound(5) })
            }
            Ty::StraightStairsDown => {
                let b = orient(-1, -7, 5, 11, 8);
                if !self.free(&b) {
                    return None;
                }
                piece("shssd", b, r, |_, _| Kind::StraightStairsDown)
            }
            Ty::StairsDown => {
                let b = orient(-1, -7, 5, 11, 5);
                if !self.free(&b) {
                    return None;
                }
                piece("shsd", b, r, |_, _| Kind::StairsDown { source: false })
            }
            Ty::FiveCrossing => {
                let b = orient(-4, -3, 10, 9, 11);
                if !self.free(&b) {
                    return None;
                }
                piece("sh5c", b, r, |r, _| {
                    let left_low = r.next_bool();
                    let left_high = r.next_bool();
                    let right_low = r.next_bool();
                    Kind::FiveCrossing { left_low, left_high, right_low, right_high: r.next_int_bound(3) > 0 }
                })
            }
            Ty::ChestCorridor => {
                let b = orient(-1, -1, 5, 5, 7);
                if !self.free(&b) {
                    return None;
                }
                piece("shcc", b, r, |_, _| Kind::ChestCorridor { chest: false })
            }
            Ty::Library => {
                let mut b = orient(-4, -1, 14, 11, 15);
                if !self.free(&b) {
                    b = orient(-4, -1, 14, 6, 15);
                    if !self.free(&b) {
                        return None;
                    }
                }
                piece("shli", b, r, |_, b| Kind::Library { tall: b.y_span() > 6 })
            }
            Ty::PortalRoom => {
                let b = orient(-4, -1, 11, 8, 16);
                if !self.free(&b) {
                    return None;
                }
                SPiece::new("shpr", depth, b, d, Door::Opening, Kind::PortalRoom { mob: false })
            }
        })
    }
}

/// The parent piece's box, orientation and depth (what `addChildren` reads).
struct Src {
    bb: BoundingBox,
    o: Dir,
    depth: i32,
}

/// `SmoothStoneSelector`.
fn smooth_stone(r: &mut Random, _x: i32, _y: i32, _z: i32, edge: bool) -> u16 {
    if edge {
        let f = r.next_float();
        if f < 0.2 {
            bs!("cracked_stone_bricks")
        } else if f < 0.5 {
            bs!("mossy_stone_bricks")
        } else if f < 0.55 {
            bs!("infested_stone_bricks")
        } else {
            bs!("stone_bricks")
        }
    } else {
        bs!("cave_air")
    }
}

impl SPiece {
    #[allow(clippy::too_many_arguments)]
    fn stone_box(&self, w: &mut Region, cbb: &BoundingBox, r: &mut Random, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, skip_air: bool) {
        self.b.fill_with(w, cbb, x0, y0, z0, x1, y1, z1, skip_air, r, &mut smooth_stone);
    }

    #[allow(clippy::too_many_arguments)]
    fn fill(&self, w: &mut Region, cbb: &BoundingBox, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, s: u16) {
        self.b.fill(w, cbb, x0, y0, z0, x1, y1, z1, s, s, false);
    }

    fn put(&self, w: &mut Region, cbb: &BoundingBox, s: u16, x: i32, y: i32, z: i32) {
        self.b.place(w, s, x, y, z, cbb);
    }

    /// `generateSmallDoor`.
    fn small_door(&self, w: &mut Region, cbb: &BoundingBox, door: Door, x: i32, y: i32, z: i32) {
        let bricks = bs!("stone_bricks");
        match door {
            Door::Opening => self.fill(w, cbb, x, y, z, x + 2, y + 2, z, bs!("cave_air")),
            Door::WoodDoor | Door::IronDoor => {
                for (dx, dy) in [(0, 0), (0, 1), (0, 2), (1, 2), (2, 2), (2, 1), (2, 0)] {
                    self.put(w, cbb, bricks, x + dx, y + dy, z);
                }
                if door == Door::WoodDoor {
                    self.put(w, cbb, bs!("oak_door"), x + 1, y, z);
                    self.put(w, cbb, bs!("oak_door[half=upper]"), x + 1, y + 1, z);
                } else {
                    self.put(w, cbb, bs!("iron_door"), x + 1, y, z);
                    self.put(w, cbb, bs!("iron_door[half=upper]"), x + 1, y + 1, z);
                    self.put(w, cbb, bs!("stone_button[facing=north]"), x + 2, y + 1, z + 1);
                    self.put(w, cbb, bs!("stone_button[facing=south]"), x + 2, y + 1, z - 1);
                }
            }
            Door::Grates => {
                let air = bs!("cave_air");
                self.put(w, cbb, air, x + 1, y, z);
                self.put(w, cbb, air, x + 1, y + 1, z);
                self.put(w, cbb, bs!("iron_bars[west=true]"), x, y, z);
                self.put(w, cbb, bs!("iron_bars[west=true]"), x, y + 1, z);
                let ew = bs!("iron_bars[east=true,west=true]");
                self.put(w, cbb, ew, x, y + 2, z);
                self.put(w, cbb, ew, x + 1, y + 2, z);
                self.put(w, cbb, ew, x + 2, y + 2, z);
                self.put(w, cbb, bs!("iron_bars[east=true]"), x + 2, y + 1, z);
                self.put(w, cbb, bs!("iron_bars[east=true]"), x + 2, y, z);
            }
        }
    }
}

impl Piece for SPiece {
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
        t.insert("EntryDoor", Tag::String(self.door.name().into()));
        let b = |v: bool| Tag::Byte(v as i8);
        match &self.kind {
            Kind::ChestCorridor { chest } => {
                t.insert("Chest", b(*chest));
            }
            Kind::Filler { steps } => {
                t.insert("Steps", Tag::Int(*steps));
            }
            Kind::FiveCrossing { left_low, left_high, right_low, right_high } => {
                t.insert("leftLow", b(*left_low));
                t.insert("leftHigh", b(*left_high));
                t.insert("rightLow", b(*right_low));
                t.insert("rightHigh", b(*right_high));
            }
            Kind::Library { tall } => {
                t.insert("Tall", b(*tall));
            }
            Kind::PortalRoom { mob } => {
                t.insert("Mob", b(*mob));
            }
            Kind::RoomCrossing { ty } => {
                t.insert("Type", Tag::Int(*ty));
            }
            Kind::StairsDown { source } => {
                t.insert("Source", b(*source));
            }
            Kind::Straight { left, right } => {
                t.insert("Left", b(*left));
                t.insert("Right", b(*right));
            }
            Kind::LeftTurn | Kind::RightTurn | Kind::PrisonHall | Kind::StraightStairsDown => {}
        }
    }

    fn place(&mut self, w: &mut Region, _g: &Generator, r: &mut Random, cbb: &BoundingBox, _ref_pos: P) {
        let air = bs!("cave_air");
        let bricks = bs!("stone_bricks");
        let slab = bs!("smooth_stone_slab");
        let o = self.b.orientation().unwrap();
        match self.kind.clone() {
            Kind::ChestCorridor { chest } => {
                self.stone_box(w, cbb, r, 0, 0, 0, 4, 4, 6, true);
                self.small_door(w, cbb, self.door, 1, 1, 0);
                self.small_door(w, cbb, Door::Opening, 1, 1, 6);
                self.fill(w, cbb, 3, 1, 2, 3, 1, 4, bricks);
                let sb = bs!("stone_brick_slab");
                self.put(w, cbb, sb, 3, 1, 1);
                self.put(w, cbb, sb, 3, 1, 5);
                self.put(w, cbb, sb, 3, 2, 2);
                self.put(w, cbb, sb, 3, 2, 4);
                for z in 2..=4 {
                    self.put(w, cbb, sb, 2, 1, z);
                }
                if !chest && cbb.is_inside(self.b.world_pos(3, 2, 3)) {
                    self.kind = Kind::ChestCorridor { chest: true };
                    self.b.create_chest(w, cbb, r, 3, 2, 3, "minecraft:chests/stronghold_corridor");
                }
            }
            Kind::Filler { steps } => {
                for i in 0..steps {
                    for x in 0..=4 {
                        self.put(w, cbb, bricks, x, 0, i);
                    }
                    for y in 1..=3 {
                        self.put(w, cbb, bricks, 0, y, i);
                        self.put(w, cbb, air, 1, y, i);
                        self.put(w, cbb, air, 2, y, i);
                        self.put(w, cbb, air, 3, y, i);
                        self.put(w, cbb, bricks, 4, y, i);
                    }
                    for x in 0..=4 {
                        self.put(w, cbb, bricks, x, 4, i);
                    }
                }
            }
            Kind::FiveCrossing { left_low, left_high, right_low, right_high } => {
                self.stone_box(w, cbb, r, 0, 0, 0, 9, 8, 10, true);
                self.small_door(w, cbb, self.door, 4, 3, 0);
                if left_low {
                    self.fill(w, cbb, 0, 3, 1, 0, 5, 3, air);
                }
                if right_low {
                    self.fill(w, cbb, 9, 3, 1, 9, 5, 3, air);
                }
                if left_high {
                    self.fill(w, cbb, 0, 5, 7, 0, 7, 9, air);
                }
                if right_high {
                    self.fill(w, cbb, 9, 5, 7, 9, 7, 9, air);
                }
                self.fill(w, cbb, 5, 1, 10, 7, 3, 10, air);
                self.stone_box(w, cbb, r, 1, 2, 1, 8, 2, 6, false);
                self.stone_box(w, cbb, r, 4, 1, 5, 4, 4, 9, false);
                self.stone_box(w, cbb, r, 8, 1, 5, 8, 4, 9, false);
                self.stone_box(w, cbb, r, 1, 4, 7, 3, 4, 9, false);
                self.stone_box(w, cbb, r, 1, 3, 5, 3, 3, 6, false);
                self.fill(w, cbb, 1, 3, 4, 3, 3, 4, slab);
                self.fill(w, cbb, 1, 4, 6, 3, 4, 6, slab);
                self.stone_box(w, cbb, r, 5, 1, 7, 7, 1, 8, false);
                self.fill(w, cbb, 5, 1, 9, 7, 1, 9, slab);
                self.fill(w, cbb, 5, 2, 7, 7, 2, 7, slab);
                self.fill(w, cbb, 4, 5, 7, 4, 5, 9, slab);
                self.fill(w, cbb, 8, 5, 7, 8, 5, 9, slab);
                self.fill(w, cbb, 5, 5, 7, 7, 5, 9, bs!("smooth_stone_slab[type=double]"));
                self.put(w, cbb, bs!("wall_torch[facing=south]"), 6, 5, 6);
            }
            Kind::LeftTurn | Kind::RightTurn => {
                self.stone_box(w, cbb, r, 0, 0, 0, 4, 4, 4, true);
                self.small_door(w, cbb, self.door, 1, 1, 0);
                let west_side = (o != Dir::North && o != Dir::East) == matches!(self.kind, Kind::RightTurn);
                if west_side {
                    self.fill(w, cbb, 0, 1, 1, 0, 3, 3, air);
                } else {
                    self.fill(w, cbb, 4, 1, 1, 4, 3, 3, air);
                }
            }
            Kind::Library { tall } => self.library(w, cbb, r, tall),
            Kind::PortalRoom { mob } => {
                self.portal_room(w, cbb, r);
                if !mob {
                    let p = self.b.world_pos(5, 3, 6);
                    if cbb.is_inside(p) {
                        self.kind = Kind::PortalRoom { mob: true };
                        w.set2(p, bs!("spawner"));
                        if w.has_block_entity_at(p) {
                            w.set_block_entity(p, crate::world::worldgen::feature::misc::spawner_nbt("minecraft:silverfish"));
                        }
                    }
                }
            }
            Kind::PrisonHall => {
                self.stone_box(w, cbb, r, 0, 0, 0, 8, 4, 10, true);
                self.small_door(w, cbb, self.door, 1, 1, 0);
                self.fill(w, cbb, 1, 1, 10, 3, 3, 10, air);
                self.stone_box(w, cbb, r, 4, 1, 1, 4, 3, 1, false);
                self.stone_box(w, cbb, r, 4, 1, 3, 4, 3, 3, false);
                self.stone_box(w, cbb, r, 4, 1, 7, 4, 3, 7, false);
                self.stone_box(w, cbb, r, 4, 1, 9, 4, 3, 9, false);
                let ns = bs!("iron_bars[north=true,south=true]");
                let we = bs!("iron_bars[west=true,east=true]");
                for y in 1..=3 {
                    self.put(w, cbb, ns, 4, y, 4);
                    self.put(w, cbb, bs!("iron_bars[north=true,south=true,east=true]"), 4, y, 5);
                    self.put(w, cbb, ns, 4, y, 6);
                    self.put(w, cbb, we, 5, y, 5);
                    self.put(w, cbb, we, 6, y, 5);
                    self.put(w, cbb, we, 7, y, 5);
                }
                self.put(w, cbb, ns, 4, 3, 2);
                self.put(w, cbb, ns, 4, 3, 8);
                let bottom = bs!("iron_door[facing=west]");
                let top = bs!("iron_door[facing=west,half=upper]");
                self.put(w, cbb, bottom, 4, 1, 2);
                self.put(w, cbb, top, 4, 2, 2);
                self.put(w, cbb, bottom, 4, 1, 8);
                self.put(w, cbb, top, 4, 2, 8);
            }
            Kind::RoomCrossing { ty } => self.room_crossing(w, cbb, r, ty),
            Kind::StairsDown { .. } => {
                self.stone_box(w, cbb, r, 0, 0, 0, 4, 10, 4, true);
                self.small_door(w, cbb, self.door, 1, 7, 0);
                self.small_door(w, cbb, Door::Opening, 1, 1, 4);
                self.put(w, cbb, bricks, 2, 6, 1);
                self.put(w, cbb, bricks, 1, 5, 1);
                self.put(w, cbb, slab, 1, 6, 1);
                self.put(w, cbb, bricks, 1, 5, 2);
                self.put(w, cbb, bricks, 1, 4, 3);
                self.put(w, cbb, slab, 1, 5, 3);
                self.put(w, cbb, bricks, 2, 4, 3);
                self.put(w, cbb, bricks, 3, 3, 3);
                self.put(w, cbb, slab, 3, 4, 3);
                self.put(w, cbb, bricks, 3, 3, 2);
                self.put(w, cbb, bricks, 3, 2, 1);
                self.put(w, cbb, slab, 3, 3, 1);
                self.put(w, cbb, bricks, 2, 2, 1);
                self.put(w, cbb, bricks, 1, 1, 1);
                self.put(w, cbb, slab, 1, 2, 1);
                self.put(w, cbb, bricks, 1, 1, 2);
                self.put(w, cbb, slab, 1, 1, 3);
            }
            Kind::Straight { left, right } => {
                self.stone_box(w, cbb, r, 0, 0, 0, 4, 4, 6, true);
                self.small_door(w, cbb, self.door, 1, 1, 0);
                self.small_door(w, cbb, Door::Opening, 1, 1, 6);
                let east = bs!("wall_torch[facing=east]");
                let west = bs!("wall_torch[facing=west]");
                self.b.maybe_place(w, cbb, r, 0.1, 1, 2, 1, east);
                self.b.maybe_place(w, cbb, r, 0.1, 3, 2, 1, west);
                self.b.maybe_place(w, cbb, r, 0.1, 1, 2, 5, east);
                self.b.maybe_place(w, cbb, r, 0.1, 3, 2, 5, west);
                if left {
                    self.fill(w, cbb, 0, 1, 2, 0, 3, 4, air);
                }
                if right {
                    self.fill(w, cbb, 4, 1, 2, 4, 3, 4, air);
                }
            }
            Kind::StraightStairsDown => {
                self.stone_box(w, cbb, r, 0, 0, 0, 4, 10, 7, true);
                self.small_door(w, cbb, self.door, 1, 7, 0);
                self.small_door(w, cbb, Door::Opening, 1, 1, 7);
                let stairs = bs!("cobblestone_stairs[facing=south]");
                for i in 0..6 {
                    for x in 1..=3 {
                        self.put(w, cbb, stairs, x, 6 - i, 1 + i);
                    }
                    if i < 5 {
                        for x in 1..=3 {
                            self.put(w, cbb, bricks, x, 5 - i, 1 + i);
                        }
                    }
                }
            }
        }
    }
}

impl SPiece {
    fn library(&mut self, w: &mut Region, cbb: &BoundingBox, r: &mut Random, tall: bool) {
        let height = if tall { 11 } else { 6 };
        let planks = bs!("oak_planks");
        let shelf = bs!("bookshelf");
        self.stone_box(w, cbb, r, 0, 0, 0, 13, height - 1, 14, true);
        self.small_door(w, cbb, self.door, 4, 1, 0);
        self.b.maybe_fill(w, cbb, r, 0.07, 2, 1, 1, 11, 4, 13, bs!("cobweb"), bs!("cobweb"), false, false);
        for d in 1..=13 {
            if (d - 1) % 4 == 0 {
                self.fill(w, cbb, 1, 1, d, 1, 4, d, planks);
                self.fill(w, cbb, 12, 1, d, 12, 4, d, planks);
                self.put(w, cbb, bs!("wall_torch[facing=east]"), 2, 3, d);
                self.put(w, cbb, bs!("wall_torch[facing=west]"), 11, 3, d);
                if tall {
                    self.fill(w, cbb, 1, 6, d, 1, 9, d, planks);
                    self.fill(w, cbb, 12, 6, d, 12, 9, d, planks);
                }
            } else {
                self.fill(w, cbb, 1, 1, d, 1, 4, d, shelf);
                self.fill(w, cbb, 12, 1, d, 12, 4, d, shelf);
                if tall {
                    self.fill(w, cbb, 1, 6, d, 1, 9, d, shelf);
                    self.fill(w, cbb, 12, 6, d, 12, 9, d, shelf);
                }
            }
        }
        for d in (3..12).step_by(2) {
            self.fill(w, cbb, 3, 1, d, 4, 3, d, shelf);
            self.fill(w, cbb, 6, 1, d, 7, 3, d, shelf);
            self.fill(w, cbb, 9, 1, d, 10, 3, d, shelf);
        }
        if tall {
            self.fill(w, cbb, 1, 5, 1, 3, 5, 13, planks);
            self.fill(w, cbb, 10, 5, 1, 12, 5, 13, planks);
            self.fill(w, cbb, 4, 5, 1, 9, 5, 2, planks);
            self.fill(w, cbb, 4, 5, 12, 9, 5, 13, planks);
            self.put(w, cbb, planks, 9, 5, 11);
            self.put(w, cbb, planks, 8, 5, 11);
            self.put(w, cbb, planks, 9, 5, 10);
            let we = bs!("oak_fence[west=true,east=true]");
            let ns = bs!("oak_fence[north=true,south=true]");
            self.fill(w, cbb, 3, 6, 3, 3, 6, 11, ns);
            self.fill(w, cbb, 10, 6, 3, 10, 6, 9, ns);
            self.fill(w, cbb, 4, 6, 2, 9, 6, 2, we);
            self.fill(w, cbb, 4, 6, 12, 7, 6, 12, we);
            self.put(w, cbb, bs!("oak_fence[north=true,east=true]"), 3, 6, 2);
            self.put(w, cbb, bs!("oak_fence[south=true,east=true]"), 3, 6, 12);
            self.put(w, cbb, bs!("oak_fence[north=true,west=true]"), 10, 6, 2);
            for i in 0..=2 {
                self.put(w, cbb, bs!("oak_fence[south=true,west=true]"), 8 + i, 6, 12 - i);
                if i != 2 {
                    self.put(w, cbb, bs!("oak_fence[north=true,east=true]"), 8 + i, 6, 11 - i);
                }
            }
            let ladder = bs!("ladder[facing=south]");
            for y in 1..=7 {
                self.put(w, cbb, ladder, 10, y, 13);
            }
            let e = bs!("oak_fence[east=true]");
            let wf = bs!("oak_fence[west=true]");
            self.put(w, cbb, e, 6, 9, 7);
            self.put(w, cbb, wf, 7, 9, 7);
            self.put(w, cbb, e, 6, 8, 7);
            self.put(w, cbb, wf, 7, 8, 7);
            let nswe = bs!("oak_fence[north=true,south=true,west=true,east=true]");
            self.put(w, cbb, nswe, 6, 7, 7);
            self.put(w, cbb, nswe, 7, 7, 7);
            self.put(w, cbb, e, 5, 7, 7);
            self.put(w, cbb, wf, 8, 7, 7);
            self.put(w, cbb, bs!("oak_fence[east=true,north=true]"), 6, 7, 6);
            self.put(w, cbb, bs!("oak_fence[east=true,south=true]"), 6, 7, 8);
            self.put(w, cbb, bs!("oak_fence[west=true,north=true]"), 7, 7, 6);
            self.put(w, cbb, bs!("oak_fence[west=true,south=true]"), 7, 7, 8);
            let torch = bs!("torch");
            for (x, z) in [(5, 7), (8, 7), (6, 6), (6, 8), (7, 6), (7, 8)] {
                self.put(w, cbb, torch, x, 8, z);
            }
        }
        self.b.create_chest(w, cbb, r, 3, 3, 5, "minecraft:chests/stronghold_library");
        if tall {
            self.put(w, cbb, bs!("cave_air"), 12, 9, 1);
            self.b.create_chest(w, cbb, r, 12, 8, 1, "minecraft:chests/stronghold_library");
        }
    }

    /// `PortalRoom.postProcess` up to the spawner.
    fn portal_room(&self, w: &mut Region, cbb: &BoundingBox, r: &mut Random) {
        self.stone_box(w, cbb, r, 0, 0, 0, 10, 7, 15, false);
        self.small_door(w, cbb, Door::Grates, 4, 1, 0);
        self.stone_box(w, cbb, r, 1, 6, 1, 1, 6, 14, false);
        self.stone_box(w, cbb, r, 9, 6, 1, 9, 6, 14, false);
        self.stone_box(w, cbb, r, 2, 6, 1, 8, 6, 2, false);
        self.stone_box(w, cbb, r, 2, 6, 14, 8, 6, 14, false);
        self.stone_box(w, cbb, r, 1, 1, 1, 2, 1, 4, false);
        self.stone_box(w, cbb, r, 8, 1, 1, 9, 1, 4, false);
        let lava = bs!("lava");
        self.fill(w, cbb, 1, 1, 1, 1, 1, 3, lava);
        self.fill(w, cbb, 9, 1, 1, 9, 1, 3, lava);
        self.stone_box(w, cbb, r, 3, 1, 8, 7, 1, 12, false);
        self.fill(w, cbb, 4, 1, 9, 6, 1, 11, lava);
        let ns = bs!("iron_bars[north=true,south=true]");
        let we = bs!("iron_bars[west=true,east=true]");
        for z in (3..14).step_by(2) {
            self.fill(w, cbb, 0, 3, z, 0, 4, z, ns);
            self.fill(w, cbb, 10, 3, z, 10, 4, z, ns);
        }
        for x in (2..9).step_by(2) {
            self.fill(w, cbb, x, 3, 15, x, 4, 15, we);
        }
        let stairs = bs!("stone_brick_stairs[facing=north]");
        self.stone_box(w, cbb, r, 4, 1, 5, 6, 1, 7, false);
        self.stone_box(w, cbb, r, 4, 2, 6, 6, 2, 7, false);
        self.stone_box(w, cbb, r, 4, 3, 7, 6, 3, 7, false);
        for x in 4..=6 {
            self.put(w, cbb, stairs, x, 1, 4);
            self.put(w, cbb, stairs, x, 2, 5);
            self.put(w, cbb, stairs, x, 3, 6);
        }
        let mut eyes = [false; 12];
        let mut all = true;
        for e in eyes.iter_mut() {
            *e = r.next_float() > 0.9;
            all &= *e;
        }
        let frame = |facing: usize, eye: bool| -> u16 {
            [
                bs!("end_portal_frame[facing=north,eye=false]"),
                bs!("end_portal_frame[facing=north,eye=true]"),
                bs!("end_portal_frame[facing=south,eye=false]"),
                bs!("end_portal_frame[facing=south,eye=true]"),
                bs!("end_portal_frame[facing=east,eye=false]"),
                bs!("end_portal_frame[facing=east,eye=true]"),
                bs!("end_portal_frame[facing=west,eye=false]"),
                bs!("end_portal_frame[facing=west,eye=true]"),
            ][facing * 2 + eye as usize]
        };
        let spots = [(4, 8), (5, 8), (6, 8), (4, 12), (5, 12), (6, 12), (3, 9), (3, 10), (3, 11), (7, 9), (7, 10), (7, 11)];
        for (i, (x, z)) in spots.into_iter().enumerate() {
            self.put(w, cbb, frame(i / 3, eyes[i]), x, 3, z);
        }
        if all {
            let portal = bs!("end_portal");
            for z in 9..=11 {
                for x in 4..=6 {
                    self.put(w, cbb, portal, x, 3, z);
                }
            }
        }
    }

    fn room_crossing(&self, w: &mut Region, cbb: &BoundingBox, r: &mut Random, ty: i32) {
        let air = bs!("cave_air");
        let bricks = bs!("stone_bricks");
        let slab = bs!("smooth_stone_slab");
        self.stone_box(w, cbb, r, 0, 0, 0, 10, 6, 10, true);
        self.small_door(w, cbb, self.door, 4, 1, 0);
        self.fill(w, cbb, 4, 1, 10, 6, 3, 10, air);
        self.fill(w, cbb, 0, 1, 4, 0, 3, 6, air);
        self.fill(w, cbb, 10, 1, 4, 10, 3, 6, air);
        match ty {
            0 => {
                self.put(w, cbb, bricks, 5, 1, 5);
                self.put(w, cbb, bricks, 5, 2, 5);
                self.put(w, cbb, bricks, 5, 3, 5);
                self.put(w, cbb, bs!("wall_torch[facing=west]"), 4, 3, 5);
                self.put(w, cbb, bs!("wall_torch[facing=east]"), 6, 3, 5);
                self.put(w, cbb, bs!("wall_torch[facing=south]"), 5, 3, 4);
                self.put(w, cbb, bs!("wall_torch[facing=north]"), 5, 3, 6);
                for (x, z) in [(4, 4), (4, 5), (4, 6), (6, 4), (6, 5), (6, 6), (5, 4), (5, 6)] {
                    self.put(w, cbb, slab, x, 1, z);
                }
            }
            1 => {
                for i in 0..5 {
                    self.put(w, cbb, bricks, 3, 1, 3 + i);
                    self.put(w, cbb, bricks, 7, 1, 3 + i);
                    self.put(w, cbb, bricks, 3 + i, 1, 3);
                    self.put(w, cbb, bricks, 3 + i, 1, 7);
                }
                self.put(w, cbb, bricks, 5, 1, 5);
                self.put(w, cbb, bricks, 5, 2, 5);
                self.put(w, cbb, bricks, 5, 3, 5);
                self.put(w, cbb, bs!("water"), 5, 4, 5);
            }
            2 => {
                let cobble = bs!("cobblestone");
                for z in 1..=9 {
                    self.put(w, cbb, cobble, 1, 3, z);
                    self.put(w, cbb, cobble, 9, 3, z);
                }
                for x in 1..=9 {
                    self.put(w, cbb, cobble, x, 3, 1);
                    self.put(w, cbb, cobble, x, 3, 9);
                }
                for (x, y, z) in [(5, 1, 4), (5, 1, 6), (5, 3, 4), (5, 3, 6), (4, 1, 5), (6, 1, 5), (4, 3, 5), (6, 3, 5)] {
                    self.put(w, cbb, cobble, x, y, z);
                }
                for y in 1..=3 {
                    self.put(w, cbb, cobble, 4, y, 4);
                    self.put(w, cbb, cobble, 6, y, 4);
                    self.put(w, cbb, cobble, 4, y, 6);
                    self.put(w, cbb, cobble, 6, y, 6);
                }
                self.put(w, cbb, bs!("wall_torch"), 5, 3, 5);
                let planks = bs!("oak_planks");
                for z in 2..=8 {
                    self.put(w, cbb, planks, 2, 3, z);
                    self.put(w, cbb, planks, 3, 3, z);
                    if z <= 3 || z >= 7 {
                        self.put(w, cbb, planks, 4, 3, z);
                        self.put(w, cbb, planks, 5, 3, z);
                        self.put(w, cbb, planks, 6, 3, z);
                    }
                    self.put(w, cbb, planks, 7, 3, z);
                    self.put(w, cbb, planks, 8, 3, z);
                }
                let ladder = bs!("ladder[facing=west]");
                self.put(w, cbb, ladder, 9, 1, 3);
                self.put(w, cbb, ladder, 9, 2, 3);
                self.put(w, cbb, ladder, 9, 3, 3);
                self.b.create_chest(w, cbb, r, 3, 4, 8, "minecraft:chests/stronghold_crossing");
            }
            _ => {}
        }
    }
}

/// The piece as it was saved.
pub fn read(id: &str, c: &Compound) -> Option<Box<dyn Piece>> {
    let (name, kind) = match id {
        "shcc" => ("shcc", Kind::ChestCorridor { chest: c.flag("Chest") }),
        "shfc" => ("shfc", Kind::Filler { steps: c.int("Steps").unwrap_or(0) as i32 }),
        "sh5c" => {
            let kind = Kind::FiveCrossing { left_low: c.flag("leftLow"), left_high: c.flag("leftHigh"), right_low: c.flag("rightLow"), right_high: c.flag("rightHigh") };
            ("sh5c", kind)
        }
        "shlt" => ("shlt", Kind::LeftTurn),
        "shrt" => ("shrt", Kind::RightTurn),
        "shli" => ("shli", Kind::Library { tall: c.flag("Tall") }),
        "shpr" => ("shpr", Kind::PortalRoom { mob: c.flag("Mob") }),
        "shph" => ("shph", Kind::PrisonHall),
        "shrc" => ("shrc", Kind::RoomCrossing { ty: c.int("Type").unwrap_or(0) as i32 }),
        "shsd" => ("shsd", Kind::StairsDown { source: c.flag("Source") }),
        "shstart" => ("shstart", Kind::StairsDown { source: c.flag("Source") }),
        "shs" => ("shs", Kind::Straight { left: c.flag("Left"), right: c.flag("Right") }),
        "shssd" => ("shssd", Kind::StraightStairsDown),
        _ => return None,
    };
    let door = [Door::Opening, Door::WoodDoor, Door::Grates, Door::IronDoor].into_iter().find(|d| c.str("EntryDoor") == Some(d.name()))?;
    let b = PieceBase::read(name, c)?;
    b.orientation()?;
    Some(Box::new(SPiece { b, door, kind }))
}
