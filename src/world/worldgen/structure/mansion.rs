//! Woodland mansions (`WoodlandMansionStructure`, `WoodlandMansionPieces`).
//!
//! The floor plan is grown on 11x11 grids of 8-block cells (`MansionGrid`), then walked to
//! place template pieces: outer walls, roofs, corridors, carpets, inner walls and rooms. All
//! of it draws from the structure's random in vanilla's order.

use super::bb::BoundingBox;
use super::piece::{Mirror, PieceBase, Rotation, create_chest};
use super::scattered::structure_mob;
use super::template::{Processor, Settings, TemplatePiece, zero_position_with_transform};
use super::{Gc, Piece, Start};
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::feature::level::*;
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::terrain::Generator;
use std::sync::Arc;

const ROOM_1X1: i32 = 65536;
const ROOM_1X2: i32 = 131072;
const ROOM_2X2: i32 = 262144;
const ROOM_ORIGIN: i32 = 1048576;
const ROOM_DOOR: i32 = 2097152;
const ROOM_STAIRS: i32 = 4194304;
const ROOM_CORRIDOR: i32 = 8388608;
const ROOM_TYPE_MASK: i32 = 983040;
const ROOM_ID_MASK: i32 = 65535;

fn sx(d: Dir) -> i32 {
    d.step().0
}
fn sz(d: Dir) -> i32 {
    d.step().2
}

/// `BlockPos.rotate`.
fn rotate_pos(p: P, r: Rotation) -> P {
    match r {
        Rotation::Cw90 => P::new(-p.z, p.y, p.x),
        Rotation::Cw180 => P::new(-p.x, p.y, -p.z),
        Rotation::Ccw90 => P::new(p.z, p.y, -p.x),
        Rotation::None => p,
    }
}

// ---------------------------------------------------------------- grid

/// `SimpleGrid`.
#[derive(Clone)]
struct Grid {
    cells: Vec<i32>,
    width: i32,
    height: i32,
    outside: i32,
}

impl Grid {
    fn new(width: i32, height: i32, outside: i32) -> Grid {
        Grid { cells: vec![0; (width * height) as usize], width, height, outside }
    }
    fn set(&mut self, x: i32, y: i32, v: i32) {
        if x >= 0 && x < self.width && y >= 0 && y < self.height {
            self.cells[(x * self.height + y) as usize] = v;
        }
    }
    fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, v: i32) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.set(x, y, v);
            }
        }
    }
    fn get(&self, x: i32, y: i32) -> i32 {
        if x >= 0 && x < self.width && y >= 0 && y < self.height { self.cells[(x * self.height + y) as usize] } else { self.outside }
    }
    fn setif(&mut self, x: i32, y: i32, if_v: i32, v: i32) {
        if self.get(x, y) == if_v {
            self.set(x, y, v);
        }
    }
    fn edges_to(&self, x: i32, y: i32, v: i32) -> bool {
        self.get(x - 1, y) == v || self.get(x + 1, y) == v || self.get(x, y + 1) == v || self.get(x, y - 1) == v
    }
}

fn is_house(g: &Grid, x: i32, y: i32) -> bool {
    matches!(g.get(x, y), 1..=4)
}

/// `MansionGrid`.
struct MansionGrid {
    base: Grid,
    third: Grid,
    floors: [Grid; 3],
    entrance_x: i32,
    entrance_y: i32,
}

impl MansionGrid {
    fn new(r: &mut Random) -> MansionGrid {
        let (ex, ey) = (7, 4);
        let mut base = Grid::new(11, 11, 5);
        base.fill(ex, ey, ex + 1, ey + 1, 3);
        base.fill(ex - 1, ey, ex - 1, ey + 1, 2);
        base.fill(ex + 2, ey - 2, ex + 3, ey + 3, 5);
        base.fill(ex + 1, ey - 2, ex + 1, ey - 1, 1);
        base.fill(ex + 1, ey + 2, ex + 1, ey + 3, 1);
        base.set(ex - 1, ey - 1, 1);
        base.set(ex - 1, ey + 2, 1);
        base.fill(0, 0, 11, 1, 5);
        base.fill(0, 9, 11, 11, 5);
        corridor(r, &mut base, ex, ey - 2, Dir::West, 6);
        corridor(r, &mut base, ex, ey + 3, Dir::West, 6);
        corridor(r, &mut base, ex - 2, ey - 1, Dir::West, 3);
        corridor(r, &mut base, ex - 2, ey + 2, Dir::West, 3);
        while clean_edges(&mut base) {}
        let mut floors = [Grid::new(11, 11, 5), Grid::new(11, 11, 5), Grid::new(11, 11, 5)];
        identify_rooms(r, &base, &mut floors[0]);
        identify_rooms(r, &base, &mut floors[1]);
        floors[0].fill(ex + 1, ey, ex + 1, ey + 1, ROOM_CORRIDOR);
        floors[1].fill(ex + 1, ey, ex + 1, ey + 1, ROOM_CORRIDOR);
        let third = Grid::new(base.width, base.height, 5);
        let mut m = MansionGrid { base, third, floors, entrance_x: ex, entrance_y: ey };
        m.setup_third_floor(r);
        let third = m.third.clone();
        identify_rooms(r, &third, &mut m.floors[2]);
        m
    }

    fn is_room_id(&self, x: i32, y: i32, floor: usize, room_id: i32) -> bool {
        (self.floors[floor].get(x, y) & ROOM_ID_MASK) == room_id
    }

    fn room_1x2_direction(&self, x: i32, y: i32, floor: usize, room_id: i32) -> Option<Dir> {
        Dir::HORIZONTAL.into_iter().find(|&d| self.is_room_id(x + sx(d), y + sz(d), floor, room_id))
    }

    fn setup_third_floor(&mut self, r: &mut Random) {
        let mut potential = Vec::new();
        for y in 0..self.third.height {
            for x in 0..self.third.width {
                let data = self.floors[1].get(x, y);
                if data & ROOM_TYPE_MASK == ROOM_1X2 && data & ROOM_DOOR == ROOM_DOOR {
                    potential.push((x, y));
                }
            }
        }
        let (w, h) = (self.third.width, self.third.height);
        if potential.is_empty() {
            self.third.fill(0, 0, w, h, 5);
            return;
        }
        let (rx, ry) = potential[r.next_int_bound(potential.len() as i32) as usize];
        let data = self.floors[1].get(rx, ry);
        self.floors[1].set(rx, ry, data | ROOM_STAIRS);
        let dir = self.room_1x2_direction(rx, ry, 1, data & ROOM_ID_MASK).expect("1x2 room has a second cell");
        let (end_x, end_y) = (rx + sx(dir), ry + sz(dir));
        for y in 0..h {
            for x in 0..w {
                if !is_house(&self.base, x, y) {
                    self.third.set(x, y, 5);
                } else if x == rx && y == ry {
                    self.third.set(x, y, 3);
                } else if x == end_x && y == end_y {
                    self.third.set(x, y, 3);
                    self.floors[2].set(x, y, ROOM_CORRIDOR);
                }
            }
        }
        let dirs: Vec<Dir> = Dir::HORIZONTAL.into_iter().filter(|&d| self.third.get(end_x + sx(d), end_y + sz(d)) == 0).collect();
        if dirs.is_empty() {
            self.third.fill(0, 0, w, h, 5);
            self.floors[1].set(rx, ry, data);
        } else {
            let d = dirs[r.next_int_bound(dirs.len() as i32) as usize];
            corridor(r, &mut self.third, end_x + sx(d), end_y + sz(d), d, 4);
            while clean_edges(&mut self.third) {}
        }
    }
}

/// `recursiveCorridor`.
fn corridor(r: &mut Random, g: &mut Grid, x: i32, y: i32, heading: Dir, depth: i32) {
    if depth <= 0 {
        return;
    }
    let (hx, hz) = (sx(heading), sz(heading));
    g.set(x, y, 1);
    g.setif(x + hx, y + hz, 0, 1);
    for _ in 0..8 {
        let next = Dir::from_2d(r.next_int_bound(4));
        if next != heading.opposite() && (next != Dir::East || !r.next_bool()) {
            let (nx, ny) = (x + hx, y + hz);
            let (dx, dz) = (sx(next), sz(next));
            if g.get(nx + dx, ny + dz) == 0 && g.get(nx + dx * 2, ny + dz * 2) == 0 {
                corridor(r, g, x + hx + dx, y + hz + dz, next, depth - 1);
                break;
            }
        }
    }
    let (cw, ccw) = (heading.clockwise(), heading.counter_clockwise());
    g.setif(x + sx(cw), y + sz(cw), 0, 2);
    g.setif(x + sx(ccw), y + sz(ccw), 0, 2);
    g.setif(x + hx + sx(cw), y + hz + sz(cw), 0, 2);
    g.setif(x + hx + sx(ccw), y + hz + sz(ccw), 0, 2);
    g.setif(x + hx * 2, y + hz * 2, 0, 2);
    g.setif(x + sx(cw) * 2, y + sz(cw) * 2, 0, 2);
    g.setif(x + sx(ccw) * 2, y + sz(ccw) * 2, 0, 2);
}

/// `cleanEdges`.
fn clean_edges(g: &mut Grid) -> bool {
    let mut touched = false;
    for y in 0..g.height {
        for x in 0..g.width {
            if g.get(x, y) != 0 {
                continue;
            }
            let direct = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().filter(|(dx, dy)| is_house(g, x + dx, y + dy)).count();
            if direct >= 3 {
                g.set(x, y, 2);
                touched = true;
            } else if direct == 2 {
                let diagonal = [(1, 1), (-1, 1), (1, -1), (-1, -1)].iter().filter(|(dx, dy)| is_house(g, x + dx, y + dy)).count();
                if diagonal <= 1 {
                    g.set(x, y, 2);
                    touched = true;
                }
            }
        }
    }
    touched
}

/// `identifyRooms`.
fn identify_rooms(r: &mut Random, from: &Grid, rooms: &mut Grid) {
    let mut cells = Vec::new();
    for y in 0..from.height {
        for x in 0..from.width {
            if from.get(x, y) == 2 {
                cells.push((x, y));
            }
        }
    }
    shuffle(&mut cells, r);
    let mut room_id = 10;
    for (x, y) in cells {
        if rooms.get(x, y) != 0 {
            continue;
        }
        let (mut x0, mut x1, mut y0, mut y1) = (x, x, y, y);
        let free = |dx: i32, dy: i32| rooms.get(x + dx, y + dy) == 0 && from.get(x + dx, y + dy) == 2;
        let mut ty = ROOM_1X1;
        if free(1, 0) && free(0, 1) && free(1, 1) {
            x1 += 1;
            y1 += 1;
            ty = ROOM_2X2;
        } else if free(-1, 0) && free(0, 1) && free(-1, 1) {
            x0 -= 1;
            y1 += 1;
            ty = ROOM_2X2;
        } else if free(-1, 0) && free(0, -1) && free(-1, -1) {
            x0 -= 1;
            y0 -= 1;
            ty = ROOM_2X2;
        } else if free(1, 0) {
            x1 += 1;
            ty = ROOM_1X2;
        } else if free(0, 1) {
            y1 += 1;
            ty = ROOM_1X2;
        } else if free(-1, 0) {
            x0 -= 1;
            ty = ROOM_1X2;
        } else if free(0, -1) {
            y0 -= 1;
            ty = ROOM_1X2;
        }
        let mut door_x = if r.next_bool() { x0 } else { x1 };
        let mut door_y = if r.next_bool() { y0 } else { y1 };
        let mut door_flag = ROOM_DOOR;
        if !from.edges_to(door_x, door_y, 1) {
            door_x = if door_x == x0 { x1 } else { x0 };
            door_y = if door_y == y0 { y1 } else { y0 };
            if !from.edges_to(door_x, door_y, 1) {
                door_y = if door_y == y0 { y1 } else { y0 };
                if !from.edges_to(door_x, door_y, 1) {
                    door_x = if door_x == x0 { x1 } else { x0 };
                    door_y = if door_y == y0 { y1 } else { y0 };
                    if !from.edges_to(door_x, door_y, 1) {
                        door_flag = 0;
                        door_x = x0;
                        door_y = y0;
                    }
                }
            }
        }
        for ry in y0..=y1 {
            for rx in x0..=x1 {
                if rx == door_x && ry == door_y {
                    rooms.set(rx, ry, ROOM_ORIGIN | door_flag | ty | room_id);
                } else {
                    rooms.set(rx, ry, ty | room_id);
                }
            }
        }
        room_id += 1;
    }
}

// ---------------------------------------------------------------- room names

/// `FirstFloorRoomCollection` (floor 0), `SecondFloorRoomCollection` (1) and
/// `ThirdFloorRoomCollection` (2, same as the second).
fn room_1x1(r: &mut Random, floor: usize) -> String {
    if floor == 0 { format!("1x1_a{}", r.next_int_bound(5) + 1) } else { format!("1x1_b{}", r.next_int_bound(5) + 1) }
}
fn room_1x1_secret(r: &mut Random) -> String {
    format!("1x1_as{}", r.next_int_bound(4) + 1)
}
fn room_1x2_side(r: &mut Random, floor: usize, stairs: bool) -> String {
    if floor == 0 {
        format!("1x2_a{}", r.next_int_bound(9) + 1)
    } else if stairs {
        "1x2_c_stairs".into()
    } else {
        format!("1x2_c{}", r.next_int_bound(4) + 1)
    }
}
fn room_1x2_front(r: &mut Random, floor: usize, stairs: bool) -> String {
    if floor == 0 {
        format!("1x2_b{}", r.next_int_bound(5) + 1)
    } else if stairs {
        "1x2_d_stairs".into()
    } else {
        format!("1x2_d{}", r.next_int_bound(5) + 1)
    }
}
fn room_1x2_secret(r: &mut Random, floor: usize) -> String {
    if floor == 0 { format!("1x2_s{}", r.next_int_bound(2) + 1) } else { format!("1x2_se{}", r.next_int_bound(1) + 1) }
}
fn room_2x2(r: &mut Random, floor: usize) -> String {
    if floor == 0 { format!("2x2_a{}", r.next_int_bound(4) + 1) } else { format!("2x2_b{}", r.next_int_bound(5) + 1) }
}

// ---------------------------------------------------------------- placer

/// `PlacementData`.
struct Data {
    rot: Rotation,
    pos: P,
    wall: &'static str,
}

/// `MansionPiecePlacer`.
struct Placer<'a> {
    r: &'a mut Random,
    start_x: i32,
    start_y: i32,
    pieces: Vec<Box<dyn Piece>>,
}

impl Placer<'_> {
    fn add(&mut self, name: &str, pos: P, rot: Rotation) {
        self.add_m(name, pos, rot, Mirror::None);
    }
    fn add_m(&mut self, name: &str, pos: P, rot: Rotation, mirror: Mirror) {
        self.pieces.push(Box::new(MansionPiece::new(name, pos, rot, mirror)));
    }

    /// The cell's corner: `origin` moved `8 + (y - startY) * 8` south and `(x - startX) * 8 +
    /// east` east, in the mansion's rotation.
    fn cell(&self, origin: P, rot: Rotation, x: i32, y: i32, east: i32) -> P {
        origin.rel_n(rot.rotate(Dir::South), 8 + (y - self.start_y) * 8).rel_n(rot.rotate(Dir::East), east + (x - self.start_x) * 8)
    }

    fn create(&mut self, origin: P, rotation: Rotation, m: &MansionGrid) {
        let mut data = Data { rot: rotation, pos: origin, wall: "wall_flat" };
        self.entrance(&mut data);
        let mut second = Data { rot: data.rot, pos: data.pos.above_n(8), wall: "wall_window" };
        let (base, third) = (&m.base, &m.third);
        self.start_x = m.entrance_x + 1;
        self.start_y = m.entrance_y + 1;
        let (end_x, end_y) = (m.entrance_x + 1, m.entrance_y);
        let (sx0, sy0) = (self.start_x, self.start_y);
        self.outer_walls(&mut data, base, Dir::South, sx0, sy0, end_x, end_y);
        self.outer_walls(&mut second, base, Dir::South, sx0, sy0, end_x, end_y);
        let mut third_data = Data { rot: data.rot, pos: data.pos.above_n(19), wall: "wall_window" };
        'find: for y in 0..third.height {
            for x in (0..third.width).rev() {
                if is_house(third, x, y) {
                    third_data.pos = third_data.pos.rel_n(rotation.rotate(Dir::South), 8 + (y - self.start_y) * 8);
                    third_data.pos = third_data.pos.rel_n(rotation.rotate(Dir::East), (x - self.start_x) * 8);
                    self.wall_piece(&mut third_data);
                    self.outer_walls(&mut third_data, third, Dir::South, x, y, x, y);
                    break 'find;
                }
            }
        }
        self.roof(origin.above_n(16), rotation, base, Some(third));
        self.roof(origin.above_n(27), rotation, third, None);

        for floor in 0..3usize {
            let floor_origin = origin.above_n(8 * floor as i32 + if floor == 2 { 3 } else { 0 });
            let rooms = &m.floors[floor];
            let grid = if floor == 2 { third } else { base };
            let south_piece = if floor == 0 { "carpet_south_1" } else { "carpet_south_2" };
            let west_piece = if floor == 0 { "carpet_west_1" } else { "carpet_west_2" };
            let corridor_at = |x: i32, y: i32| grid.get(x, y) == 1 || rooms.get(x, y) & ROOM_CORRIDOR == ROOM_CORRIDOR;
            for y in 0..grid.height {
                for x in 0..grid.width {
                    if grid.get(x, y) != 1 {
                        continue;
                    }
                    let pos = self.cell(floor_origin, rotation, x, y, 0);
                    self.add("corridor_floor", pos, rotation);
                    if corridor_at(x, y - 1) {
                        self.add("carpet_north", pos.rel_n(rotation.rotate(Dir::East), 1).above(), rotation);
                    }
                    if corridor_at(x + 1, y) {
                        self.add("carpet_east", pos.rel_n(rotation.rotate(Dir::South), 1).rel_n(rotation.rotate(Dir::East), 5).above(), rotation);
                    }
                    if corridor_at(x, y + 1) {
                        self.add(south_piece, pos.rel_n(rotation.rotate(Dir::South), 5).rel_n(rotation.rotate(Dir::West), 1), rotation);
                    }
                    if corridor_at(x - 1, y) {
                        self.add(west_piece, pos.rel_n(rotation.rotate(Dir::West), 1).rel_n(rotation.rotate(Dir::North), 1), rotation);
                    }
                }
            }

            let wall_piece = if floor == 0 { "indoors_wall_1" } else { "indoors_wall_2" };
            let door_piece = if floor == 0 { "indoors_door_1" } else { "indoors_door_2" };
            for y in 0..grid.height {
                for x in 0..grid.width {
                    let mut third_start = floor == 2 && grid.get(x, y) == 3;
                    if grid.get(x, y) != 2 && !third_start {
                        continue;
                    }
                    let data = rooms.get(x, y);
                    let room_type = data & ROOM_TYPE_MASK;
                    let room_id = data & ROOM_ID_MASK;
                    third_start = third_start && data & ROOM_CORRIDOR == ROOM_CORRIDOR;
                    let mut door_dirs = Vec::new();
                    if data & ROOM_DOOR == ROOM_DOOR {
                        door_dirs.extend(Dir::HORIZONTAL.into_iter().filter(|&d| grid.get(x + sx(d), y + sz(d)) == 1));
                    }
                    let door = if !door_dirs.is_empty() {
                        Some(door_dirs[self.r.next_int_bound(door_dirs.len() as i32) as usize])
                    } else if data & ROOM_ORIGIN == ROOM_ORIGIN {
                        Some(Dir::Up)
                    } else {
                        None
                    };
                    let room_pos = self.cell(floor_origin, rotation, x, y, -1);
                    let pick = |d: Dir| if door == Some(d) { door_piece } else { wall_piece };
                    if is_house(grid, x - 1, y) && !m.is_room_id(x - 1, y, floor, room_id) {
                        self.add(pick(Dir::West), room_pos, rotation);
                    }
                    if grid.get(x + 1, y) == 1 && !third_start {
                        self.add(pick(Dir::East), room_pos.rel_n(rotation.rotate(Dir::East), 8), rotation);
                    }
                    if is_house(grid, x, y + 1) && !m.is_room_id(x, y + 1, floor, room_id) {
                        let pos = room_pos.rel_n(rotation.rotate(Dir::South), 7).rel_n(rotation.rotate(Dir::East), 7);
                        self.add(pick(Dir::South), pos, rotation.then(Rotation::Cw90));
                    }
                    if grid.get(x, y - 1) == 1 && !third_start {
                        let pos = room_pos.rel_n(rotation.rotate(Dir::North), 1).rel_n(rotation.rotate(Dir::East), 7);
                        self.add(pick(Dir::North), pos, rotation.then(Rotation::Cw90));
                    }
                    if room_type == ROOM_1X1 {
                        self.room_1x1(room_pos, rotation, door, floor);
                    } else if room_type == ROOM_1X2 && door.is_some() {
                        let room_dir = m.room_1x2_direction(x, y, floor, room_id);
                        let stairs = data & ROOM_STAIRS == ROOM_STAIRS;
                        self.room_1x2(room_pos, rotation, room_dir, door.unwrap(), floor, stairs);
                    } else if room_type == ROOM_2X2 && door.is_some() && door != Some(Dir::Up) {
                        let mut room_dir = door.unwrap().clockwise();
                        if !m.is_room_id(x + sx(room_dir), y + sz(room_dir), floor, room_id) {
                            room_dir = room_dir.opposite();
                        }
                        self.room_2x2(room_pos, rotation, room_dir, door.unwrap(), floor);
                    } else if room_type == ROOM_2X2 && door == Some(Dir::Up) {
                        let pos = room_pos.rel_n(rotation.rotate(Dir::East), 1);
                        self.add_m("2x2_s1", pos, rotation, Mirror::None);
                    }
                }
            }
        }
    }

    /// `traverseOuterWalls`.
    #[allow(clippy::too_many_arguments)]
    fn outer_walls(&mut self, data: &mut Data, g: &Grid, mut dir: Dir, start_x: i32, start_y: i32, end_x: i32, end_y: i32) {
        let (mut gx, mut gy) = (start_x, start_y);
        let start_dir = dir;
        loop {
            if !is_house(g, gx + sx(dir), gy + sz(dir)) {
                self.turn(data);
                dir = dir.clockwise();
                if gx != end_x || gy != end_y || start_dir != dir {
                    self.wall_piece(data);
                }
            } else if is_house(g, gx + sx(dir) + sx(dir.counter_clockwise()), gy + sz(dir) + sz(dir.counter_clockwise())) {
                self.inner_turn(data);
                gx += sx(dir);
                gy += sz(dir);
                dir = dir.counter_clockwise();
            } else {
                gx += sx(dir);
                gy += sz(dir);
                if gx != end_x || gy != end_y || start_dir != dir {
                    self.wall_piece(data);
                }
            }
            if !(gx != end_x || gy != end_y || start_dir != dir) {
                break;
            }
        }
    }

    /// `createRoof`.
    fn roof(&mut self, origin: P, rot: Rotation, g: &Grid, above: Option<&Grid>) {
        let e = rot.rotate(Dir::East);
        let s = rot.rotate(Dir::South);
        let wd = rot.rotate(Dir::West);
        let n = rot.rotate(Dir::North);
        let h = |x: i32, y: i32| is_house(g, x, y);
        for y in 0..g.height {
            for x in 0..g.width {
                let p = self.cell(origin, rot, x, y, 0);
                let is_above = above.is_some_and(|a| is_house(a, x, y));
                if h(x, y) && !is_above {
                    self.add("roof", p.above_n(3), rot);
                    if !h(x + 1, y) {
                        self.add("roof_front", p.rel_n(e, 6), rot);
                    }
                    if !h(x - 1, y) {
                        self.add("roof_front", p.rel_n(e, 0).rel_n(s, 7), rot.then(Rotation::Cw180));
                    }
                    if !h(x, y - 1) {
                        self.add("roof_front", p.rel_n(wd, 1), rot.then(Rotation::Ccw90));
                    }
                    if !h(x, y + 1) {
                        self.add("roof_front", p.rel_n(e, 6).rel_n(s, 6), rot.then(Rotation::Cw90));
                    }
                }
            }
        }
        if let Some(above) = above {
            for y in 0..g.height {
                for x in 0..g.width {
                    let p = self.cell(origin, rot, x, y, 0);
                    if !(h(x, y) && is_house(above, x, y)) {
                        continue;
                    }
                    if !h(x + 1, y) {
                        self.add("small_wall", p.rel_n(e, 7), rot);
                    }
                    if !h(x - 1, y) {
                        self.add("small_wall", p.rel_n(wd, 1).rel_n(s, 6), rot.then(Rotation::Cw180));
                    }
                    if !h(x, y - 1) {
                        self.add("small_wall", p.rel_n(wd, 0).rel_n(n, 1), rot.then(Rotation::Ccw90));
                    }
                    if !h(x, y + 1) {
                        self.add("small_wall", p.rel_n(e, 6).rel_n(s, 7), rot.then(Rotation::Cw90));
                    }
                    if !h(x + 1, y) {
                        if !h(x, y - 1) {
                            self.add("small_wall_corner", p.rel_n(e, 7).rel_n(n, 2), rot);
                        }
                        if !h(x, y + 1) {
                            self.add("small_wall_corner", p.rel_n(e, 8).rel_n(s, 7), rot.then(Rotation::Cw90));
                        }
                    }
                    if !h(x - 1, y) {
                        if !h(x, y - 1) {
                            self.add("small_wall_corner", p.rel_n(wd, 2).rel_n(n, 1), rot.then(Rotation::Ccw90));
                        }
                        if !h(x, y + 1) {
                            self.add("small_wall_corner", p.rel_n(wd, 1).rel_n(s, 8), rot.then(Rotation::Cw180));
                        }
                    }
                }
            }
        }
        for y in 0..g.height {
            for x in 0..g.width {
                let p = self.cell(origin, rot, x, y, 0);
                let is_above = above.is_some_and(|a| is_house(a, x, y));
                if !(h(x, y) && !is_above) {
                    continue;
                }
                if !h(x + 1, y) {
                    let p2 = p.rel_n(e, 6);
                    if !h(x, y + 1) {
                        self.add("roof_corner", p2.rel_n(s, 6), rot);
                    } else if h(x + 1, y + 1) {
                        self.add("roof_inner_corner", p2.rel_n(s, 5), rot);
                    }
                    if !h(x, y - 1) {
                        self.add("roof_corner", p2, rot.then(Rotation::Ccw90));
                    } else if h(x + 1, y - 1) {
                        self.add("roof_inner_corner", p.rel_n(e, 9).rel_n(n, 2), rot.then(Rotation::Cw90));
                    }
                }
                if !h(x - 1, y) {
                    let p2 = p.rel_n(e, 0).rel_n(s, 0);
                    if !h(x, y + 1) {
                        self.add("roof_corner", p2.rel_n(s, 6), rot.then(Rotation::Cw90));
                    } else if h(x - 1, y + 1) {
                        self.add("roof_inner_corner", p2.rel_n(s, 8).rel_n(wd, 3), rot.then(Rotation::Ccw90));
                    }
                    if !h(x, y - 1) {
                        self.add("roof_corner", p2, rot.then(Rotation::Cw180));
                    } else if h(x - 1, y - 1) {
                        self.add("roof_inner_corner", p2.rel_n(s, 1), rot.then(Rotation::Cw180));
                    }
                }
            }
        }
    }

    fn entrance(&mut self, data: &mut Data) {
        let west = data.rot.rotate(Dir::West);
        self.add("entrance", data.pos.rel_n(west, 9), data.rot);
        data.pos = data.pos.rel_n(data.rot.rotate(Dir::South), 16);
    }

    fn wall_piece(&mut self, data: &mut Data) {
        self.add(data.wall, data.pos.rel_n(data.rot.rotate(Dir::East), 7), data.rot);
        data.pos = data.pos.rel_n(data.rot.rotate(Dir::South), 8);
    }

    fn turn(&mut self, data: &mut Data) {
        data.pos = data.pos.rel_n(data.rot.rotate(Dir::South), -1);
        self.add("wall_corner", data.pos, data.rot);
        data.pos = data.pos.rel_n(data.rot.rotate(Dir::South), -7);
        data.pos = data.pos.rel_n(data.rot.rotate(Dir::West), -6);
        data.rot = data.rot.then(Rotation::Cw90);
    }

    fn inner_turn(&mut self, data: &mut Data) {
        data.pos = data.pos.rel_n(data.rot.rotate(Dir::South), 6);
        data.pos = data.pos.rel_n(data.rot.rotate(Dir::East), 8);
        data.rot = data.rot.then(Rotation::Ccw90);
    }

    fn room_1x1(&mut self, room_pos: P, rotation: Rotation, door: Option<Dir>, floor: usize) {
        let mut piece_rot = Rotation::None;
        let mut name = room_1x1(self.r, floor);
        if door != Some(Dir::East) {
            match door {
                Some(Dir::North) => piece_rot = piece_rot.then(Rotation::Ccw90),
                Some(Dir::West) => piece_rot = piece_rot.then(Rotation::Cw180),
                Some(Dir::South) => piece_rot = piece_rot.then(Rotation::Cw90),
                _ => name = room_1x1_secret(self.r),
            }
        }
        let o = zero_position_with_transform(P::new(1, 0, 0), Mirror::None, piece_rot, 7, 7);
        let piece_rot = piece_rot.then(rotation);
        let o = rotate_pos(o, rotation);
        self.add(&name, room_pos.offset(o.x, 0, o.z), piece_rot);
    }

    fn room_1x2(&mut self, room_pos: P, rot: Rotation, room_dir: Option<Dir>, door: Dir, floor: usize, stairs: bool) {
        use Dir::*;
        let e = rot.rotate(East);
        let s = rot.rotate(South);
        // (side entrance?, east, south, rotation, mirror)
        let (side, pos, r, m) = match (door, room_dir) {
            (East, Some(South)) => (Some(true), room_pos.rel_n(e, 1), rot, Mirror::None),
            (East, Some(North)) => (Some(true), room_pos.rel_n(e, 1).rel_n(s, 6), rot, Mirror::LeftRight),
            (West, Some(North)) => (Some(true), room_pos.rel_n(e, 7).rel_n(s, 6), rot.then(Rotation::Cw180), Mirror::None),
            (West, Some(South)) => (Some(true), room_pos.rel_n(e, 7), rot, Mirror::FrontBack),
            (South, Some(East)) => (Some(true), room_pos.rel_n(e, 1), rot.then(Rotation::Cw90), Mirror::LeftRight),
            (South, Some(West)) => (Some(true), room_pos.rel_n(e, 7), rot.then(Rotation::Cw90), Mirror::None),
            (North, Some(West)) => (Some(true), room_pos.rel_n(e, 7).rel_n(s, 6), rot.then(Rotation::Cw90), Mirror::FrontBack),
            (North, Some(East)) => (Some(true), room_pos.rel_n(e, 1).rel_n(s, 6), rot.then(Rotation::Ccw90), Mirror::None),
            (South, Some(North)) => (Some(false), room_pos.rel_n(e, 1).rel_n(rot.rotate(North), 8), rot, Mirror::None),
            (North, Some(South)) => (Some(false), room_pos.rel_n(e, 7).rel_n(s, 14), rot.then(Rotation::Cw180), Mirror::None),
            (West, Some(East)) => (Some(false), room_pos.rel_n(e, 15), rot.then(Rotation::Cw90), Mirror::None),
            (East, Some(West)) => (Some(false), room_pos.rel_n(rot.rotate(West), 7).rel_n(s, 6), rot.then(Rotation::Ccw90), Mirror::None),
            (Up, Some(East)) => (None, room_pos.rel_n(e, 15), rot.then(Rotation::Cw90), Mirror::None),
            (Up, Some(South)) => (None, room_pos.rel_n(e, 1).rel_n(rot.rotate(North), 0), rot, Mirror::None),
            _ => return,
        };
        let name = match side {
            Some(true) => room_1x2_side(self.r, floor, stairs),
            Some(false) => room_1x2_front(self.r, floor, stairs),
            None => room_1x2_secret(self.r, floor),
        };
        self.add_m(&name, pos, r, m);
    }

    fn room_2x2(&mut self, room_pos: P, rotation: Rotation, room_dir: Dir, door: Dir, floor: usize) {
        use Dir::*;
        let (east, south, rot, mirror) = match (door, room_dir) {
            (East, South) => (-7, 0, rotation, Mirror::None),
            (East, North) => (-7, 6, rotation, Mirror::LeftRight),
            (North, East) => (1, 14, rotation.then(Rotation::Ccw90), Mirror::None),
            (North, West) => (7, 14, rotation.then(Rotation::Ccw90), Mirror::LeftRight),
            (South, West) => (7, -8, rotation.then(Rotation::Cw90), Mirror::None),
            (South, East) => (1, -8, rotation.then(Rotation::Cw90), Mirror::LeftRight),
            (West, North) => (15, 6, rotation.then(Rotation::Cw180), Mirror::None),
            (West, South) => (15, 0, rotation, Mirror::FrontBack),
            _ => (0, 0, rotation, Mirror::None),
        };
        let pos = room_pos.rel_n(rotation.rotate(East), east).rel_n(rotation.rotate(South), south);
        let name = room_2x2(self.r, floor);
        self.add_m(&name, pos, rot, mirror);
    }
}

// ---------------------------------------------------------------- structure

/// `WoodlandMansionStructure.findGenerationPoint` + `WoodlandMansionPieces.generateMansion`.
pub fn generate(gc: &mut Gc) -> Option<Vec<Box<dyn Piece>>> {
    let (x, z) = (gc.cx * 16 + 7, gc.cz * 16 + 7);
    if !gc.could_exist_in_terrain_column(x, z) {
        return None;
    }
    let rot = Rotation::random(&mut gc.random);
    // getLowestYIn5by5Box
    let (ox, oz) = match rot {
        Rotation::Cw90 => (-5, 5),
        Rotation::Cw180 => (-5, -5),
        Rotation::Ccw90 => (5, -5),
        Rotation::None => (5, 5),
    };
    let y = gc.lowest_y_at(x, z, ox, oz);
    if y < 60 {
        return None;
    }
    let start = P::new(x, y, z);
    if !gc.is_valid_biome(start) {
        return None;
    }
    let grid = MansionGrid::new(&mut gc.random);
    let mut placer = Placer { r: &mut gc.random, start_x: 0, start_y: 0, pieces: Vec::new() };
    placer.create(start, rot, &grid);
    Some(placer.pieces)
}

/// `WoodlandMansionStructure.afterPlace`: cobblestone under the mansion down to the ground.
pub fn after_place(start: &Start, w: &mut Region, cbb: &BoundingBox) {
    let bb = start.pieces_box();
    let y0 = bb.min_y;
    let cobble = default_state("cobblestone");
    for x in cbb.min_x..=cbb.max_x {
        for z in cbb.min_z..=cbb.max_z {
            let p = P::new(x, y0, z);
            if w.is_air(p) || !bb.is_inside(p) || !start.pieces.iter().any(|pc| pc.bb().is_inside(p)) {
                continue;
            }
            let mut y = y0 - 1;
            while y > w.min_y {
                let q = P::new(x, y, z);
                let s = w.get(q);
                if !is_air(s) && !liquid(s) {
                    break;
                }
                w.set2(q, cobble);
                y -= 1;
            }
        }
    }
}

// ---------------------------------------------------------------- piece

fn settings(rot: Rotation, mirror: Mirror) -> Settings {
    Settings { rotation: rot, mirror, ignore_entities: true, processors: vec![Arc::new(Processor::ignore(&["structure_block"]))], ..Default::default() }
}

/// `WoodlandMansionPiece`.
pub struct MansionPiece {
    t: TemplatePiece,
}

impl MansionPiece {
    fn new(name: &str, pos: P, rot: Rotation, mirror: Mirror) -> Self {
        let loc = format!("minecraft:woodland_mansion/{name}");
        MansionPiece { t: TemplatePiece::new("wmp", 0, &loc, name.to_string(), settings(rot, mirror), pos) }
    }
}

impl Piece for MansionPiece {
    fn base(&self) -> &PieceBase {
        &self.t.b
    }
    fn base_mut(&mut self) -> &mut PieceBase {
        &mut self.t.b
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn save(&self, t: &mut Compound) {
        self.t.save(t);
        t.insert("Rot", Tag::String(self.t.settings.rotation.name().into()));
        t.insert("Mi", Tag::String(self.t.settings.mirror.name().into()));
    }

    fn place(&mut self, w: &mut Region, _g: &Generator, r: &mut Random, cbb: &BoundingBox, ref_pos: P) {
        let rot = self.t.settings.rotation;
        self.t.place(w, r, cbb, ref_pos, |id, p, w, r, cbb| {
            if let Some(dir) = id.strip_prefix("Chest") {
                let mut chest = default_state("chest");
                let facing = match dir {
                    "West" => Some(Dir::West),
                    "East" => Some(Dir::East),
                    "South" => Some(Dir::South),
                    "North" => Some(Dir::North),
                    _ => None,
                };
                if let Some(d) = facing {
                    chest = with_prop(chest, "facing", rot.rotate(d).name());
                }
                create_chest(w, cbb, r, p, "minecraft:chests/woodland_mansion", Some(chest));
                return;
            }
            let mobs: Vec<&str> = match id {
                "Mage" => vec!["minecraft:evoker"],
                "Warrior" => vec!["minecraft:vindicator"],
                "Group of Allays" => {
                    // level.getRandom(); finalizeSpawn's draws are left to the mob code.
                    let n = w.random.next_int_bound(3) + 1;
                    vec!["minecraft:allay"; n as usize]
                }
                _ => return,
            };
            for mob in mobs {
                w.add_entity(structure_mob(mob, p));
                w.set2(p, blocks().s_air);
            }
        });
    }
}

/// The piece as it was saved.
pub fn read(_id: &str, c: &Compound) -> Option<Box<dyn Piece>> {
    let (name, pos) = TemplatePiece::read(c)?;
    Some(Box::new(MansionPiece::new(name, pos, Rotation::from_name(c.str("Rot")?)?, Mirror::from_name(c.str("Mi")?)?)))
}
