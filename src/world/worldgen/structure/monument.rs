//! Ocean monuments (`OceanMonumentStructure`, `OceanMonumentPieces`): one building piece
//! whose rooms come from a 5x5x3 room graph with random walls closed off. The start saves
//! only the building (vanilla regenerates the rooms from the seed after a load), so the
//! rooms live inside it here too.

use super::piece::{PieceBase, bs};
use super::{BiomeSet, BoundingBox, Gc, Piece};
use crate::data::reloaded::Reloaded;
use crate::nbt::Compound;
use crate::world::worldgen::feature::level::{Dir, Hm, P, Region, block_of, shuffle};
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::terrain::Generator;
use std::sync::OnceLock;

// Direction.get3DDataValue order.
const DOWN: usize = 0;
const UP: usize = 1;
const NORTH: usize = 2;
const SOUTH: usize = 3;
const WEST: usize = 4;
const EAST: usize = 5;
const STEPS: [(i32, i32, i32); 6] = [(0, -1, 0), (0, 1, 0), (0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0)];

/// `RoomDefinition`.
#[derive(Clone, Debug)]
struct Def {
    index: i32,
    conn: [Option<usize>; 6],
    open: [bool; 6],
    claimed: bool,
    source: bool,
    scan: i32,
}

/// The room graph: definitions refer to each other by position in the list.
#[derive(Clone, Debug, Default)]
struct Graph(Vec<Def>);

impl Graph {
    fn add(&mut self, index: i32) -> usize {
        self.0.push(Def { index, conn: [None; 6], open: [false; 6], claimed: false, source: false, scan: 0 });
        self.0.len() - 1
    }
    fn conn(&self, d: usize, f: usize) -> usize {
        self.0[d].conn[f].unwrap()
    }
    fn none(&self, d: usize, f: usize) -> bool {
        self.0[d].conn[f].is_none()
    }
    fn open(&self, d: usize, f: usize) -> bool {
        self.0[d].open[f]
    }
    fn index(&self, d: usize) -> i32 {
        self.0[d].index
    }
    fn count(&self, d: usize) -> i32 {
        self.0[d].open.iter().filter(|&&o| o).count() as i32
    }
    fn claimed(&self, d: usize) -> bool {
        self.0[d].claimed
    }
    fn claim(&mut self, d: usize) {
        self.0[d].claimed = true;
    }
    fn set_connection(&mut self, a: usize, f: usize, b: usize) {
        self.0[a].conn[f] = Some(b);
        self.0[b].conn[f ^ 1] = Some(a);
    }
    fn update_openings(&mut self, d: usize) {
        let c = self.0[d].conn;
        for i in 0..6 {
            self.0[d].open[i] = c[i].is_some();
        }
    }
    fn find_source(&mut self, d: usize, scan: i32) -> bool {
        if self.0[d].source {
            return true;
        }
        self.0[d].scan = scan;
        for i in 0..6 {
            if let Some(c) = self.0[d].conn[i] {
                if self.0[d].open[i] && self.0[c].scan != scan && self.find_source(c, scan) {
                    return true;
                }
            }
        }
        false
    }
}

fn room_index(x: i32, y: i32, z: i32) -> i32 {
    y * 25 + z * 5 + x
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Room {
    Core,
    DoubleX,
    DoubleXY,
    DoubleY,
    DoubleYZ,
    DoubleZ,
    Entry,
    Penthouse,
    Simple,
    SimpleTop,
    Wing,
}

struct Child {
    b: PieceBase,
    room: Room,
    /// The room's definition (unused by the wings and the penthouse).
    d: usize,
    design: i32,
}

impl Child {
    /// A grid room: `OceanMonumentPiece`'s box from the definition's index and the size in
    /// rooms.
    fn grid(room: Room, o: Dir, g: &Graph, d: usize, (w, h, dp): (i32, i32, i32), design: i32) -> Child {
        let i = g.index(d);
        let (rx, rz, ry) = (i % 5, i / 5 % 5, i / 25);
        let mut bb = PieceBase::make_bb(0, 0, 0, o, w * 8, h * 4, dp * 8);
        match o {
            Dir::North => bb.move_by(rx * 8, ry * 4, -(rz + dp) * 8 + 1),
            Dir::South => bb.move_by(rx * 8, ry * 4, rz * 8),
            Dir::West => bb.move_by(-(rz + dp) * 8 + 1, ry * 4, rx * 8),
            _ => bb.move_by(rz * 8, ry * 4, rx * 8),
        }
        Child::boxed(room, o, bb, d, design)
    }

    fn boxed(room: Room, o: Dir, bb: BoundingBox, d: usize, design: i32) -> Child {
        let mut b = PieceBase::new("omroom", 1, bb);
        b.set_orientation(Some(o));
        Child { b, room, d, design }
    }
}

pub struct Monument {
    b: PieceBase,
    graph: Graph,
    children: Vec<Child>,
}

fn surrounding() -> &'static BiomeSet {
    static S: Reloaded<BiomeSet> = Reloaded::new();
    S.get_or_init(|| BiomeSet::parse(&serde_json::Value::String("#minecraft:required_ocean_monument_surrounding".into())))
}

pub fn generate(gc: &mut Gc) -> Option<Vec<Box<dyn Piece>>> {
    let (x, z) = (gc.cx * 16 + 9, gc.cz * 16 + 9);
    let y = gc.g.settings.sea_level;
    // NoiseBiomeResolver.getBiomesWithin(x, seaLevel, z, 29): every biome must be allowed
    let (x0, y0, z0, x1, y1, z1) = ((x - 29) >> 2, (y - 29) >> 2, (z - 29) >> 2, (x + 29) >> 2, (y + 29) >> 2, (z + 29) >> 2);
    for qz in z0..=z1 {
        for qx in x0..=x1 {
            for qy in y0..=y1 {
                let b = gc.g.biome_at(&mut gc.climate, qx, qy, qz);
                if !surrounding().contains(b) {
                    return None;
                }
            }
        }
    }
    let p = gc.on_top_of_chunk_center(Hm::OceanFloorWg)?;
    if !gc.is_valid_biome(p) {
        return None;
    }
    // Vanilla builds at y 39 whatever the sea's floor is like. Land with deeper oceans can
    // ask for the floor (a key of Flint's own in the structure's file).
    let on_floor = gc.def.json.get("flint:on_sea_floor").and_then(|v| v.as_bool()) == Some(true);
    let y = if on_floor { p.y.min(39).max(gc.min_y + 8) } else { 39 };
    let r = &mut gc.random;
    let d = Dir::random_horizontal(r);
    Some(vec![Box::new(Monument::new(r, gc.cx * 16 - 29, y, gc.cz * 16 - 29, d))])
}

/// `OceanMonumentStructure.regeneratePiecesAfterLoad`: the building's saved piece says where it
/// stands and which way; its rooms are made again from the seed.
pub fn read(seed: i64, cx: i32, cz: i32, c: &Compound) -> Option<Box<dyn Piece>> {
    let b = PieceBase::read("omb", c)?;
    let mut r = Random::legacy(0);
    r.set_large_feature_seed(seed, cx, cz);
    let d = Dir::random_horizontal(&mut r);
    Some(Box::new(Monument::new(&mut r, b.bb.min_x, b.bb.min_y, b.bb.min_z, b.orientation().unwrap_or(d))))
}

impl Monument {
    /// `MonumentBuilding(random, west, north, direction)`, `y` being 39 in vanilla.
    fn new(r: &mut Random, west: i32, y: i32, north: i32, o: Dir) -> Monument {
        let mut b = PieceBase::new("omb", 0, PieceBase::make_bb(west, y, north, o, 58, 23, 58));
        b.set_orientation(Some(o));
        let mut g = Graph::default();
        let (source, core, defs) = room_graph(&mut g, r);
        g.claim(source);
        let mut children = vec![Child::grid(Room::Entry, o, &g, source, (1, 1, 1), 0), Child::grid(Room::Core, o, &g, core, (2, 2, 2), 0)];
        for &d in &defs {
            if g.claimed(d) || g.index(d) >= 75 {
                continue;
            }
            let free = |g: &Graph, d: usize, f: usize| g.open(d, f) && !g.claimed(g.conn(d, f));
            if free(&g, d, EAST) && free(&g, d, UP) && free(&g, g.conn(d, EAST), UP) {
                let e = g.conn(d, EAST);
                for x in [d, e, g.conn(d, UP), g.conn(e, UP)] {
                    g.claim(x);
                }
                children.push(Child::grid(Room::DoubleXY, o, &g, d, (2, 2, 1), 0));
            } else if free(&g, d, NORTH) && free(&g, d, UP) && free(&g, g.conn(d, NORTH), UP) {
                let n = g.conn(d, NORTH);
                for x in [d, n, g.conn(d, UP), g.conn(n, UP)] {
                    g.claim(x);
                }
                children.push(Child::grid(Room::DoubleYZ, o, &g, d, (1, 2, 2), 0));
            } else if free(&g, d, NORTH) {
                let src = if !g.open(d, NORTH) || g.claimed(g.conn(d, NORTH)) { g.conn(d, SOUTH) } else { d };
                g.claim(src);
                let n = g.conn(src, NORTH);
                g.claim(n);
                children.push(Child::grid(Room::DoubleZ, o, &g, src, (1, 1, 2), 0));
            } else if free(&g, d, EAST) {
                g.claim(d);
                let e = g.conn(d, EAST);
                g.claim(e);
                children.push(Child::grid(Room::DoubleX, o, &g, d, (2, 1, 1), 0));
            } else if free(&g, d, UP) {
                g.claim(d);
                let u = g.conn(d, UP);
                g.claim(u);
                children.push(Child::grid(Room::DoubleY, o, &g, d, (1, 2, 1), 0));
            } else if !g.open(d, WEST) && !g.open(d, EAST) && !g.open(d, NORTH) && !g.open(d, SOUTH) && !g.open(d, UP) {
                g.claim(d);
                children.push(Child::grid(Room::SimpleTop, o, &g, d, (1, 1, 1), 0));
            } else {
                g.claim(d);
                let design = r.next_int_bound(3);
                children.push(Child::grid(Room::Simple, o, &g, d, (1, 1, 1), design));
            }
        }
        let offset = b.world_pos(9, 0, 22);
        for c in children.iter_mut() {
            c.b.bb.move_by(offset.x, offset.y, offset.z);
        }
        let left = BoundingBox::from_corners(b.world_pos(1, 1, 1), b.world_pos(23, 8, 21));
        let right = BoundingBox::from_corners(b.world_pos(34, 1, 1), b.world_pos(56, 8, 21));
        let penthouse = BoundingBox::from_corners(b.world_pos(22, 13, 22), b.world_pos(35, 17, 35));
        let wing_random = r.next_int();
        children.push(Child::boxed(Room::Wing, o, left, usize::MAX, wing_random & 1));
        children.push(Child::boxed(Room::Wing, o, right, usize::MAX, wing_random.wrapping_add(1) & 1));
        children.push(Child::boxed(Room::Penthouse, o, penthouse, usize::MAX, 0));
        Monument { b, graph: g, children }
    }
}

/// `generateRoomGraph`: (source room, core room, definitions in vanilla's order).
fn room_graph(g: &mut Graph, r: &mut Random) -> (usize, usize, Vec<usize>) {
    let mut grid: [Option<usize>; 75] = [None; 75];
    for y in 0..2 {
        for x in 0..5 {
            for z in 0..4 {
                let pos = room_index(x, y, z);
                grid[pos as usize] = Some(g.add(pos));
            }
        }
    }
    for x in 1..4 {
        for z in 0..2 {
            let pos = room_index(x, 2, z);
            grid[pos as usize] = Some(g.add(pos));
        }
    }
    let source = grid[room_index(2, 0, 0) as usize].unwrap();
    for x in 0..5 {
        for z in 0..5 {
            for y in 0..3 {
                let Some(here) = grid[room_index(x, y, z) as usize] else { continue };
                for (f, &(sx, sy, sz)) in STEPS.iter().enumerate() {
                    let (nx, ny, nz) = (x + sx, y + sy, z + sz);
                    if (0..5).contains(&nx) && (0..5).contains(&nz) && (0..3).contains(&ny) {
                        if let Some(n) = grid[room_index(nx, ny, nz) as usize] {
                            g.set_connection(here, if nz == z { f } else { f ^ 1 }, n);
                        }
                    }
                }
            }
        }
    }
    let roof = g.add(1003);
    let left = g.add(1001);
    let right = g.add(1002);
    g.set_connection(grid[room_index(2, 2, 0) as usize].unwrap(), UP, roof);
    g.set_connection(grid[room_index(0, 1, 0) as usize].unwrap(), SOUTH, left);
    g.set_connection(grid[room_index(4, 1, 0) as usize].unwrap(), SOUTH, right);
    for d in [roof, left, right] {
        g.claim(d);
    }
    g.0[source].source = true;
    let core = grid[room_index(r.next_int_bound(4), 0, 2) as usize].unwrap();
    let (e, n, u) = (g.conn(core, EAST), g.conn(core, NORTH), g.conn(core, UP));
    let (en, eu, nu) = (g.conn(e, NORTH), g.conn(e, UP), g.conn(n, UP));
    let enu = g.conn(en, UP);
    for d in [core, e, n, en, u, eu, nu, enu] {
        g.claim(d);
    }
    let mut defs: Vec<usize> = Vec::new();
    for d in grid.iter().flatten() {
        g.update_openings(*d);
        defs.push(*d);
    }
    g.update_openings(roof);
    shuffle(&mut defs, r);
    let mut scan = 1;
    for &d in &defs {
        let (mut closed, mut attempts) = (0, 0);
        while closed < 2 && attempts < 5 {
            attempts += 1;
            let f = r.next_int_bound(6) as usize;
            if g.0[d].open[f] {
                let of = f ^ 1;
                let c = g.conn(d, f);
                g.0[d].open[f] = false;
                g.0[c].open[of] = false;
                let a = g.find_source(d, scan);
                scan += 1;
                let ok = a && {
                    let b = g.find_source(c, scan);
                    scan += 1;
                    b
                };
                if ok {
                    closed += 1;
                } else {
                    g.0[d].open[f] = true;
                    g.0[c].open[of] = true;
                }
            }
        }
    }
    defs.extend([roof, left, right]);
    (source, core, defs)
}

/// What a room's drawing reads: its piece, the chunk's box, the room graph and the room.
struct Cx<'a> {
    b: &'a PieceBase,
    cbb: &'a BoundingBox,
    g: &'a Graph,
    d: usize,
    design: i32,
    sea: i32,
}

/// `generateWaterBox`.
#[allow(clippy::too_many_arguments)]
fn water_box(c: &Cx, w: &mut Region, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32) {
    static KEEP: OnceLock<[u16; 4]> = OnceLock::new();
    let keep = KEEP.get_or_init(|| [bs!("ice"), bs!("packed_ice"), bs!("blue_ice"), bs!("water")].map(block_of));
    let water = bs!("water");
    let [(xa, xb), (ya, yb), (za, zb)] = c.b.part_in(c.cbb, x0, y0, z0, x1, y1, z1);
    for y in ya..=yb {
        for x in xa..=xb {
            for z in za..=zb {
                let s = c.b.get(w, x, y, z, c.cbb);
                if !keep.contains(&block_of(s)) {
                    if c.b.world_y(y) >= c.sea && s != water {
                        c.b.place(w, bs!("air"), x, y, z, c.cbb);
                    } else {
                        c.b.place(w, water, x, y, z, c.cbb);
                    }
                }
            }
        }
    }
}

/// `generateDefaultFloor`.
fn default_floor(c: &Cx, w: &mut Region, x_off: i32, z_off: i32, down_opening: bool) {
    let (b, cbb) = (c.b, c.cbb);
    let (gray, light) = (bs!("prismarine"), bs!("prismarine_bricks"));
    if down_opening {
        b.fill(w, cbb, x_off, 0, z_off, x_off + 2, 0, z_off + 7, gray, gray, false);
        b.fill(w, cbb, x_off + 5, 0, z_off, x_off + 7, 0, z_off + 7, gray, gray, false);
        b.fill(w, cbb, x_off + 3, 0, z_off, x_off + 4, 0, z_off + 2, gray, gray, false);
        b.fill(w, cbb, x_off + 3, 0, z_off + 5, x_off + 4, 0, z_off + 7, gray, gray, false);
        b.fill(w, cbb, x_off + 3, 0, z_off + 2, x_off + 4, 0, z_off + 2, light, light, false);
        b.fill(w, cbb, x_off + 3, 0, z_off + 5, x_off + 4, 0, z_off + 5, light, light, false);
        b.fill(w, cbb, x_off + 2, 0, z_off + 3, x_off + 2, 0, z_off + 4, light, light, false);
        b.fill(w, cbb, x_off + 5, 0, z_off + 3, x_off + 5, 0, z_off + 4, light, light, false);
    } else {
        b.fill(w, cbb, x_off, 0, z_off, x_off + 7, 0, z_off + 7, gray, gray, false);
    }
}

/// `generateBoxOnFillOnly`.
#[allow(clippy::too_many_arguments)]
fn fill_only(c: &Cx, w: &mut Region, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, s: u16) {
    let water = bs!("water");
    let [(xa, xb), (ya, yb), (za, zb)] = c.b.part_in(c.cbb, x0, y0, z0, x1, y1, z1);
    for y in ya..=yb {
        for x in xa..=xb {
            for z in za..=zb {
                if c.b.get(w, x, y, z, c.cbb) == water {
                    c.b.place(w, s, x, y, z, c.cbb);
                }
            }
        }
    }
}

/// `chunkIntersects`.
fn chunk_intersects(c: &Cx, x0: i32, z0: i32, x1: i32, z1: i32) -> bool {
    let (wx0, wz0, wx1, wz1) = (c.b.world_x(x0, z0), c.b.world_z(x0, z0), c.b.world_x(x1, z1), c.b.world_z(x1, z1));
    c.cbb.intersects_xz(wx0.min(wx1), wz0.min(wz1), wx0.max(wx1), wz0.max(wz1))
}

/// `spawnElder`.
fn spawn_elder(c: &Cx, w: &mut Region, x: i32, y: i32, z: i32) {
    let p = c.b.world_pos(x, y, z);
    if c.cbb.is_inside(p) {
        w.add_entity(super::scattered::structure_mob("minecraft:elder_guardian", p));
    }
}

impl Piece for Monument {
    fn base(&self) -> &PieceBase {
        &self.b
    }
    fn base_mut(&mut self) -> &mut PieceBase {
        &mut self.b
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn save(&self, _t: &mut Compound) {}

    fn place(&mut self, w: &mut Region, g: &Generator, r: &mut Random, cbb: &BoundingBox, _ref_pos: P) {
        let sea = g.settings.sea_level;
        let c = Cx { b: &self.b, cbb, g: &self.graph, d: usize::MAX, design: 0, sea };
        let b = &self.b;
        let light = bs!("prismarine_bricks");
        let water_height = sea.max(64) - b.bb.min_y;
        water_box(&c, w, 0, 0, 0, 58, water_height, 58);
        wing(&c, w, r, false, 0);
        wing(&c, w, r, true, 33);
        entrance_archs(&c, w, r);
        entrance_wall(&c, w, r);
        roof_piece(&c, w, r);
        lower_wall(&c, w, r);
        middle_wall(&c, w, r);
        upper_wall(&c, w, r);
        for pillar_x in 0..7 {
            let mut pillar_z = 0;
            while pillar_z < 7 {
                if pillar_z == 0 && pillar_x == 3 {
                    pillar_z = 6;
                }
                let (bx, bz) = (pillar_x * 9, pillar_z * 9);
                for dx in 0..4 {
                    for dz in 0..4 {
                        b.place(w, light, bx + dx, 0, bz + dz, cbb);
                        b.fill_column_down(w, light, bx + dx, -1, bz + dz, cbb);
                    }
                }
                if pillar_x != 0 && pillar_x != 6 {
                    pillar_z += 6;
                } else {
                    pillar_z += 1;
                }
            }
        }
        for i in 0..5 {
            water_box(&c, w, -1 - i, i * 2, -1 - i, -1 - i, 23, 58 + i);
            water_box(&c, w, 58 + i, i * 2, -1 - i, 58 + i, 23, 58 + i);
            water_box(&c, w, -i, i * 2, -1 - i, 57 + i, 23, -1 - i);
            water_box(&c, w, -i, i * 2, 58 + i, 57 + i, 23, 58 + i);
        }
        for child in &self.children {
            if !child.b.bb.intersects(cbb) {
                continue;
            }
            let c = Cx { b: &child.b, cbb, g: &self.graph, d: child.d, design: child.design, sea };
            match child.room {
                Room::Core => core_room(&c, w, r),
                Room::DoubleX => double_x_room(&c, w, r),
                Room::DoubleXY => double_xy_room(&c, w, r),
                Room::DoubleY => double_y_room(&c, w, r),
                Room::DoubleYZ => double_yz_room(&c, w, r),
                Room::DoubleZ => double_z_room(&c, w, r),
                Room::Entry => entry_room(&c, w, r),
                Room::Penthouse => penthouse(&c, w, r),
                Room::Simple => simple_room(&c, w, r),
                Room::SimpleTop => simple_top_room(&c, w, r),
                Room::Wing => wing_room(&c, w, r),
            }
        }
    }
}

// ---------------------------------------------------------------- drawing (converted from
// vanilla with tools/j2r.py)

/// `MonumentBuilding.generateWing`.
fn wing(c: &Cx, w: &mut Region, _r: &mut Random, is_flipped: bool, xoff: i32) {
    let (b, cbb) = (c.b, c.cbb);
    if chunk_intersects(c, xoff, 0, xoff + 23, 20) {
        b.fill(w, cbb, xoff + 0, 0, 0, xoff + 24, 0, 20, bs!("prismarine"), bs!("prismarine"), false);
        water_box(c, w, xoff + 0, 1, 0, xoff + 24, 10, 20);

        for i in 0..4 {
            b.fill(w, cbb, xoff + i, i + 1, i, xoff + i, i + 1, 20, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, xoff + i + 7, i + 5, i + 7, xoff + i + 7, i + 5, 20, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, xoff + 17 - i, i + 5, i + 7, xoff + 17 - i, i + 5, 20, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, xoff + 24 - i, i + 1, i, xoff + 24 - i, i + 1, 20, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, xoff + i + 1, i + 1, i, xoff + 23 - i, i + 1, i, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, xoff + i + 8, i + 5, i + 7, xoff + 16 - i, i + 5, i + 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }

        b.fill(w, cbb, xoff + 4, 4, 4, xoff + 6, 4, 20, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, xoff + 7, 4, 4, xoff + 17, 4, 6, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, xoff + 18, 4, 4, xoff + 20, 4, 20, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, xoff + 11, 8, 11, xoff + 13, 8, 20, bs!("prismarine"), bs!("prismarine"), false);
        b.place(w, bs!("prismarine_bricks"), xoff + 12, 9, 12, cbb);
        b.place(w, bs!("prismarine_bricks"), xoff + 12, 9, 15, cbb);
        b.place(w, bs!("prismarine_bricks"), xoff + 12, 9, 18, cbb);
        let left_pos = xoff + if is_flipped { 19 } else { 5 };
        let right_pos = xoff + if is_flipped { 5 } else { 19 };

        for z in (5..=20).rev().step_by(3) {
            b.place(w, bs!("prismarine_bricks"), left_pos, 5, z, cbb);
        }

        for z in (7..=19).rev().step_by(3) {
            b.place(w, bs!("prismarine_bricks"), right_pos, 5, z, cbb);
        }

        for i in 0..4 {
            let pos = if is_flipped { xoff + 24 - (17 - i * 3) } else { xoff + 17 - i * 3 };
            b.place(w, bs!("prismarine_bricks"), pos, 5, 5, cbb);
        }

        b.place(w, bs!("prismarine_bricks"), right_pos, 5, 5, cbb);
        b.fill(w, cbb, xoff + 11, 1, 12, xoff + 13, 7, 12, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, xoff + 12, 1, 11, xoff + 12, 7, 13, bs!("prismarine"), bs!("prismarine"), false);
    }
}

/// `MonumentBuilding.generateEntranceArchs`.
fn entrance_archs(c: &Cx, w: &mut Region, _r: &mut Random) {
    let (b, cbb) = (c.b, c.cbb);
    if chunk_intersects(c, 22, 5, 35, 17) {
        water_box(c, w, 25, 0, 0, 32, 8, 20);

        for i in 0..4 {
            b.fill(w, cbb, 24, 2, 5 + i * 4, 24, 4, 5 + i * 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 22, 4, 5 + i * 4, 23, 4, 5 + i * 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.place(w, bs!("prismarine_bricks"), 25, 5, 5 + i * 4, cbb);
            b.place(w, bs!("prismarine_bricks"), 26, 6, 5 + i * 4, cbb);
            b.place(w, bs!("sea_lantern"), 26, 5, 5 + i * 4, cbb);
            b.fill(w, cbb, 33, 2, 5 + i * 4, 33, 4, 5 + i * 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 34, 4, 5 + i * 4, 35, 4, 5 + i * 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.place(w, bs!("prismarine_bricks"), 32, 5, 5 + i * 4, cbb);
            b.place(w, bs!("prismarine_bricks"), 31, 6, 5 + i * 4, cbb);
            b.place(w, bs!("sea_lantern"), 31, 5, 5 + i * 4, cbb);
            b.fill(w, cbb, 27, 6, 5 + i * 4, 30, 6, 5 + i * 4, bs!("prismarine"), bs!("prismarine"), false);
        }
    }
}

/// `MonumentBuilding.generateEntranceWall`.
fn entrance_wall(c: &Cx, w: &mut Region, _r: &mut Random) {
    let (b, cbb) = (c.b, c.cbb);
    if chunk_intersects(c, 15, 20, 42, 21) {
        b.fill(w, cbb, 15, 0, 21, 42, 0, 21, bs!("prismarine"), bs!("prismarine"), false);
        water_box(c, w, 26, 1, 21, 31, 3, 21);
        b.fill(w, cbb, 21, 12, 21, 36, 12, 21, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 17, 11, 21, 40, 11, 21, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 16, 10, 21, 41, 10, 21, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 15, 7, 21, 42, 9, 21, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 16, 6, 21, 41, 6, 21, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 17, 5, 21, 40, 5, 21, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 21, 4, 21, 36, 4, 21, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 22, 3, 21, 26, 3, 21, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 31, 3, 21, 35, 3, 21, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 23, 2, 21, 25, 2, 21, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 32, 2, 21, 34, 2, 21, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 28, 4, 20, 29, 4, 21, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.place(w, bs!("prismarine_bricks"), 27, 3, 21, cbb);
        b.place(w, bs!("prismarine_bricks"), 30, 3, 21, cbb);
        b.place(w, bs!("prismarine_bricks"), 26, 2, 21, cbb);
        b.place(w, bs!("prismarine_bricks"), 31, 2, 21, cbb);
        b.place(w, bs!("prismarine_bricks"), 25, 1, 21, cbb);
        b.place(w, bs!("prismarine_bricks"), 32, 1, 21, cbb);

        for i in 0..7 {
            b.place(w, bs!("dark_prismarine"), 28 - i, 6 + i, 21, cbb);
            b.place(w, bs!("dark_prismarine"), 29 + i, 6 + i, 21, cbb);
        }

        for i in 0..4 {
            b.place(w, bs!("dark_prismarine"), 28 - i, 9 + i, 21, cbb);
            b.place(w, bs!("dark_prismarine"), 29 + i, 9 + i, 21, cbb);
        }

        b.place(w, bs!("dark_prismarine"), 28, 12, 21, cbb);
        b.place(w, bs!("dark_prismarine"), 29, 12, 21, cbb);

        for i in 0..3 {
            b.place(w, bs!("dark_prismarine"), 22 - i * 2, 8, 21, cbb);
            b.place(w, bs!("dark_prismarine"), 22 - i * 2, 9, 21, cbb);
            b.place(w, bs!("dark_prismarine"), 35 + i * 2, 8, 21, cbb);
            b.place(w, bs!("dark_prismarine"), 35 + i * 2, 9, 21, cbb);
        }

        water_box(c, w, 15, 13, 21, 42, 15, 21);
        water_box(c, w, 15, 1, 21, 15, 6, 21);
        water_box(c, w, 16, 1, 21, 16, 5, 21);
        water_box(c, w, 17, 1, 21, 20, 4, 21);
        water_box(c, w, 21, 1, 21, 21, 3, 21);
        water_box(c, w, 22, 1, 21, 22, 2, 21);
        water_box(c, w, 23, 1, 21, 24, 1, 21);
        water_box(c, w, 42, 1, 21, 42, 6, 21);
        water_box(c, w, 41, 1, 21, 41, 5, 21);
        water_box(c, w, 37, 1, 21, 40, 4, 21);
        water_box(c, w, 36, 1, 21, 36, 3, 21);
        water_box(c, w, 33, 1, 21, 34, 1, 21);
        water_box(c, w, 35, 1, 21, 35, 2, 21);
    }
}

/// `MonumentBuilding.generateRoofPiece`.
fn roof_piece(c: &Cx, w: &mut Region, _r: &mut Random) {
    let (b, cbb) = (c.b, c.cbb);
    if chunk_intersects(c, 21, 21, 36, 36) {
        b.fill(w, cbb, 21, 0, 22, 36, 0, 36, bs!("prismarine"), bs!("prismarine"), false);
        water_box(c, w, 21, 1, 22, 36, 23, 36);

        for i in 0..4 {
            b.fill(w, cbb, 21 + i, 13 + i, 21 + i, 36 - i, 13 + i, 21 + i, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 21 + i, 13 + i, 36 - i, 36 - i, 13 + i, 36 - i, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 21 + i, 13 + i, 22 + i, 21 + i, 13 + i, 35 - i, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 36 - i, 13 + i, 22 + i, 36 - i, 13 + i, 35 - i, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }

        b.fill(w, cbb, 25, 16, 25, 32, 16, 32, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 25, 17, 25, 25, 19, 25, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 32, 17, 25, 32, 19, 25, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 25, 17, 32, 25, 19, 32, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 32, 17, 32, 32, 19, 32, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.place(w, bs!("prismarine_bricks"), 26, 20, 26, cbb);
        b.place(w, bs!("prismarine_bricks"), 27, 21, 27, cbb);
        b.place(w, bs!("sea_lantern"), 27, 20, 27, cbb);
        b.place(w, bs!("prismarine_bricks"), 26, 20, 31, cbb);
        b.place(w, bs!("prismarine_bricks"), 27, 21, 30, cbb);
        b.place(w, bs!("sea_lantern"), 27, 20, 30, cbb);
        b.place(w, bs!("prismarine_bricks"), 31, 20, 31, cbb);
        b.place(w, bs!("prismarine_bricks"), 30, 21, 30, cbb);
        b.place(w, bs!("sea_lantern"), 30, 20, 30, cbb);
        b.place(w, bs!("prismarine_bricks"), 31, 20, 26, cbb);
        b.place(w, bs!("prismarine_bricks"), 30, 21, 27, cbb);
        b.place(w, bs!("sea_lantern"), 30, 20, 27, cbb);
        b.fill(w, cbb, 28, 21, 27, 29, 21, 27, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 27, 21, 28, 27, 21, 29, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 28, 21, 30, 29, 21, 30, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 30, 21, 28, 30, 21, 29, bs!("prismarine"), bs!("prismarine"), false);
    }
}

/// `MonumentBuilding.generateLowerWall`.
fn lower_wall(c: &Cx, w: &mut Region, _r: &mut Random) {
    let (b, cbb) = (c.b, c.cbb);
    if chunk_intersects(c, 0, 21, 6, 58) {
        b.fill(w, cbb, 0, 0, 21, 6, 0, 57, bs!("prismarine"), bs!("prismarine"), false);
        water_box(c, w, 0, 1, 21, 6, 7, 57);
        b.fill(w, cbb, 4, 4, 21, 6, 4, 53, bs!("prismarine"), bs!("prismarine"), false);

        for i in 0..4 {
            b.fill(w, cbb, i, i + 1, 21, i, i + 1, 57 - i, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }

        for z in (23..53).step_by((3) as usize) {
            b.place(w, bs!("prismarine_bricks"), 5, 5, z, cbb);
        }

        b.place(w, bs!("prismarine_bricks"), 5, 5, 52, cbb);

        for i in 0..4 {
            b.fill(w, cbb, i, i + 1, 21, i, i + 1, 57 - i, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }

        b.fill(w, cbb, 4, 1, 52, 6, 3, 52, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 5, 1, 51, 5, 3, 53, bs!("prismarine"), bs!("prismarine"), false);
    }

    if chunk_intersects(c, 51, 21, 58, 58) {
        b.fill(w, cbb, 51, 0, 21, 57, 0, 57, bs!("prismarine"), bs!("prismarine"), false);
        water_box(c, w, 51, 1, 21, 57, 7, 57);
        b.fill(w, cbb, 51, 4, 21, 53, 4, 53, bs!("prismarine"), bs!("prismarine"), false);

        for i in 0..4 {
            b.fill(w, cbb, 57 - i, i + 1, 21, 57 - i, i + 1, 57 - i, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }

        for z in (23..53).step_by((3) as usize) {
            b.place(w, bs!("prismarine_bricks"), 52, 5, z, cbb);
        }

        b.place(w, bs!("prismarine_bricks"), 52, 5, 52, cbb);
        b.fill(w, cbb, 51, 1, 52, 53, 3, 52, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 52, 1, 51, 52, 3, 53, bs!("prismarine"), bs!("prismarine"), false);
    }

    if chunk_intersects(c, 0, 51, 57, 57) {
        b.fill(w, cbb, 7, 0, 51, 50, 0, 57, bs!("prismarine"), bs!("prismarine"), false);
        water_box(c, w, 7, 1, 51, 50, 10, 57);

        for i in 0..4 {
            b.fill(w, cbb, i + 1, i + 1, 57 - i, 56 - i, i + 1, 57 - i, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }
    }
}

/// `MonumentBuilding.generateMiddleWall`.
fn middle_wall(c: &Cx, w: &mut Region, _r: &mut Random) {
    let (b, cbb) = (c.b, c.cbb);
    if chunk_intersects(c, 7, 21, 13, 50) {
        b.fill(w, cbb, 7, 0, 21, 13, 0, 50, bs!("prismarine"), bs!("prismarine"), false);
        water_box(c, w, 7, 1, 21, 13, 10, 50);
        b.fill(w, cbb, 11, 8, 21, 13, 8, 53, bs!("prismarine"), bs!("prismarine"), false);

        for i in 0..4 {
            b.fill(w, cbb, i + 7, i + 5, 21, i + 7, i + 5, 54, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }

        for z in (21..=45).step_by((3) as usize) {
            b.place(w, bs!("prismarine_bricks"), 12, 9, z, cbb);
        }
    }

    if chunk_intersects(c, 44, 21, 50, 54) {
        b.fill(w, cbb, 44, 0, 21, 50, 0, 50, bs!("prismarine"), bs!("prismarine"), false);
        water_box(c, w, 44, 1, 21, 50, 10, 50);
        b.fill(w, cbb, 44, 8, 21, 46, 8, 53, bs!("prismarine"), bs!("prismarine"), false);

        for i in 0..4 {
            b.fill(w, cbb, 50 - i, i + 5, 21, 50 - i, i + 5, 54, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }

        for z in (21..=45).step_by((3) as usize) {
            b.place(w, bs!("prismarine_bricks"), 45, 9, z, cbb);
        }
    }

    if chunk_intersects(c, 8, 44, 49, 54) {
        b.fill(w, cbb, 14, 0, 44, 43, 0, 50, bs!("prismarine"), bs!("prismarine"), false);
        water_box(c, w, 14, 1, 44, 43, 10, 50);

        for x in (12..=45).step_by((3) as usize) {
            b.place(w, bs!("prismarine_bricks"), x, 9, 45, cbb);
            b.place(w, bs!("prismarine_bricks"), x, 9, 52, cbb);
            if x == 12 || x == 18 || x == 24 || x == 33 || x == 39 || x == 45 {
                b.place(w, bs!("prismarine_bricks"), x, 9, 47, cbb);
                b.place(w, bs!("prismarine_bricks"), x, 9, 50, cbb);
                b.place(w, bs!("prismarine_bricks"), x, 10, 45, cbb);
                b.place(w, bs!("prismarine_bricks"), x, 10, 46, cbb);
                b.place(w, bs!("prismarine_bricks"), x, 10, 51, cbb);
                b.place(w, bs!("prismarine_bricks"), x, 10, 52, cbb);
                b.place(w, bs!("prismarine_bricks"), x, 11, 47, cbb);
                b.place(w, bs!("prismarine_bricks"), x, 11, 50, cbb);
                b.place(w, bs!("prismarine_bricks"), x, 12, 48, cbb);
                b.place(w, bs!("prismarine_bricks"), x, 12, 49, cbb);
            }
        }

        for i in 0..3 {
            b.fill(w, cbb, 8 + i, 5 + i, 54, 49 - i, 5 + i, 54, bs!("prismarine"), bs!("prismarine"), false);
        }

        b.fill(w, cbb, 11, 8, 54, 46, 8, 54, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 14, 8, 44, 43, 8, 53, bs!("prismarine"), bs!("prismarine"), false);
    }
}

/// `MonumentBuilding.generateUpperWall`.
fn upper_wall(c: &Cx, w: &mut Region, _r: &mut Random) {
    let (b, cbb) = (c.b, c.cbb);
    if chunk_intersects(c, 14, 21, 20, 43) {
        b.fill(w, cbb, 14, 0, 21, 20, 0, 43, bs!("prismarine"), bs!("prismarine"), false);
        water_box(c, w, 14, 1, 22, 20, 14, 43);
        b.fill(w, cbb, 18, 12, 22, 20, 12, 39, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 18, 12, 21, 20, 12, 21, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);

        for i in 0..4 {
            b.fill(w, cbb, i + 14, i + 9, 21, i + 14, i + 9, 43 - i, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }

        for z in (23..=39).step_by((3) as usize) {
            b.place(w, bs!("prismarine_bricks"), 19, 13, z, cbb);
        }
    }

    if chunk_intersects(c, 37, 21, 43, 43) {
        b.fill(w, cbb, 37, 0, 21, 43, 0, 43, bs!("prismarine"), bs!("prismarine"), false);
        water_box(c, w, 37, 1, 22, 43, 14, 43);
        b.fill(w, cbb, 37, 12, 22, 39, 12, 39, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 37, 12, 21, 39, 12, 21, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);

        for i in 0..4 {
            b.fill(w, cbb, 43 - i, i + 9, 21, 43 - i, i + 9, 43 - i, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }

        for z in (23..=39).step_by((3) as usize) {
            b.place(w, bs!("prismarine_bricks"), 38, 13, z, cbb);
        }
    }

    if chunk_intersects(c, 15, 37, 42, 43) {
        b.fill(w, cbb, 21, 0, 37, 36, 0, 43, bs!("prismarine"), bs!("prismarine"), false);
        water_box(c, w, 21, 1, 37, 36, 14, 43);
        b.fill(w, cbb, 21, 12, 37, 36, 12, 39, bs!("prismarine"), bs!("prismarine"), false);

        for i in 0..4 {
            b.fill(w, cbb, 15 + i, i + 9, 43 - i, 42 - i, i + 9, 43 - i, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }

        for x in (21..=36).step_by((3) as usize) {
            b.place(w, bs!("prismarine_bricks"), x, 13, 38, cbb);
        }
    }
}

/// `OceanMonumentCoreRoom.postProcess`.
fn core_room(c: &Cx, w: &mut Region, _r: &mut Random) {
    let (b, cbb) = (c.b, c.cbb);
    fill_only(c, w, 1, 8, 0, 14, 8, 14, bs!("prismarine"));
    let mut block = bs!("prismarine_bricks");
    b.fill(w, cbb, 0, 7, 0, 0, 7, 15, block, block, false);
    b.fill(w, cbb, 15, 7, 0, 15, 7, 15, block, block, false);
    b.fill(w, cbb, 1, 7, 0, 15, 7, 0, block, block, false);
    b.fill(w, cbb, 1, 7, 15, 14, 7, 15, block, block, false);

    for yx in 1..=6 {
        block = bs!("prismarine_bricks");
        if yx == 2 || yx == 6 {
            block = bs!("prismarine");
        }

        for x in (0..=15).step_by((15) as usize) {
            b.fill(w, cbb, x, yx, 0, x, yx, 1, block, block, false);
            b.fill(w, cbb, x, yx, 6, x, yx, 9, block, block, false);
            b.fill(w, cbb, x, yx, 14, x, yx, 15, block, block, false);
        }

        b.fill(w, cbb, 1, yx, 0, 1, yx, 0, block, block, false);
        b.fill(w, cbb, 6, yx, 0, 9, yx, 0, block, block, false);
        b.fill(w, cbb, 14, yx, 0, 14, yx, 0, block, block, false);
        b.fill(w, cbb, 1, yx, 15, 14, yx, 15, block, block, false);
    }

    b.fill(w, cbb, 6, 3, 6, 9, 6, 9, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
    b.fill(w, cbb, 7, 4, 7, 8, 5, 8, bs!("gold_block"), bs!("gold_block"), false);

    for yx in (3..=6).step_by((3) as usize) {
        for x in (6..=9).step_by((3) as usize) {
            b.place(w, bs!("sea_lantern"), x, yx, 6, cbb);
            b.place(w, bs!("sea_lantern"), x, yx, 9, cbb);
        }
    }

    b.fill(w, cbb, 5, 1, 6, 5, 2, 6, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 5, 1, 9, 5, 2, 9, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 10, 1, 6, 10, 2, 6, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 10, 1, 9, 10, 2, 9, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 6, 1, 5, 6, 2, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 9, 1, 5, 9, 2, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 6, 1, 10, 6, 2, 10, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 9, 1, 10, 9, 2, 10, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 5, 2, 5, 5, 6, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 5, 2, 10, 5, 6, 10, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 10, 2, 5, 10, 6, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 10, 2, 10, 10, 6, 10, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 5, 7, 1, 5, 7, 6, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 10, 7, 1, 10, 7, 6, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 5, 7, 9, 5, 7, 14, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 10, 7, 9, 10, 7, 14, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 7, 5, 6, 7, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 7, 10, 6, 7, 10, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 9, 7, 5, 14, 7, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 9, 7, 10, 14, 7, 10, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 2, 1, 2, 2, 1, 3, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 3, 1, 2, 3, 1, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 13, 1, 2, 13, 1, 3, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 12, 1, 2, 12, 1, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 2, 1, 12, 2, 1, 13, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 3, 1, 13, 3, 1, 13, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 13, 1, 12, 13, 1, 13, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 12, 1, 13, 12, 1, 13, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
}

/// `OceanMonumentDoubleXRoom.postProcess`.
fn double_x_room(c: &Cx, w: &mut Region, _r: &mut Random) {
    let (b, cbb) = (c.b, c.cbb);
    let east = c.g.conn(c.d, EAST);
    let west = c.d;
    if c.g.index(c.d) / 25 > 0 {
        default_floor(c, w, 8, 0, c.g.open(east, DOWN));
        default_floor(c, w, 0, 0, c.g.open(west, DOWN));
    }

    if c.g.none(west, UP) {
        fill_only(c, w, 1, 4, 1, 7, 4, 6, bs!("prismarine"));
    }

    if c.g.none(east, UP) {
        fill_only(c, w, 8, 4, 1, 14, 4, 6, bs!("prismarine"));
    }

    b.fill(w, cbb, 0, 3, 0, 0, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 15, 3, 0, 15, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 3, 0, 15, 3, 0, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 3, 7, 14, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 0, 2, 0, 0, 2, 7, bs!("prismarine"), bs!("prismarine"), false);
    b.fill(w, cbb, 15, 2, 0, 15, 2, 7, bs!("prismarine"), bs!("prismarine"), false);
    b.fill(w, cbb, 1, 2, 0, 15, 2, 0, bs!("prismarine"), bs!("prismarine"), false);
    b.fill(w, cbb, 1, 2, 7, 14, 2, 7, bs!("prismarine"), bs!("prismarine"), false);
    b.fill(w, cbb, 0, 1, 0, 0, 1, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 15, 1, 0, 15, 1, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 1, 0, 15, 1, 0, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 1, 7, 14, 1, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 5, 1, 0, 10, 1, 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 6, 2, 0, 9, 2, 3, bs!("prismarine"), bs!("prismarine"), false);
    b.fill(w, cbb, 5, 3, 0, 10, 3, 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.place(w, bs!("sea_lantern"), 6, 2, 3, cbb);
    b.place(w, bs!("sea_lantern"), 9, 2, 3, cbb);
    if c.g.open(west, SOUTH) {
        water_box(c, w, 3, 1, 0, 4, 2, 0);
    }

    if c.g.open(west, NORTH) {
        water_box(c, w, 3, 1, 7, 4, 2, 7);
    }

    if c.g.open(west, WEST) {
        water_box(c, w, 0, 1, 3, 0, 2, 4);
    }

    if c.g.open(east, SOUTH) {
        water_box(c, w, 11, 1, 0, 12, 2, 0);
    }

    if c.g.open(east, NORTH) {
        water_box(c, w, 11, 1, 7, 12, 2, 7);
    }

    if c.g.open(east, EAST) {
        water_box(c, w, 15, 1, 3, 15, 2, 4);
    }
}

/// `OceanMonumentDoubleXYRoom.postProcess`.
fn double_xy_room(c: &Cx, w: &mut Region, _r: &mut Random) {
    let (b, cbb) = (c.b, c.cbb);
    let east = c.g.conn(c.d, EAST);
    let west = c.d;
    let west_up = c.g.conn(west, UP);
    let east_up = c.g.conn(east, UP);
    if c.g.index(c.d) / 25 > 0 {
        default_floor(c, w, 8, 0, c.g.open(east, DOWN));
        default_floor(c, w, 0, 0, c.g.open(west, DOWN));
    }

    if c.g.none(west_up, UP) {
        fill_only(c, w, 1, 8, 1, 7, 8, 6, bs!("prismarine"));
    }

    if c.g.none(east_up, UP) {
        fill_only(c, w, 8, 8, 1, 14, 8, 6, bs!("prismarine"));
    }

    for y in 1..=7 {
        let mut block = bs!("prismarine_bricks");
        if y == 2 || y == 6 {
            block = bs!("prismarine");
        }

        b.fill(w, cbb, 0, y, 0, 0, y, 7, block, block, false);
        b.fill(w, cbb, 15, y, 0, 15, y, 7, block, block, false);
        b.fill(w, cbb, 1, y, 0, 15, y, 0, block, block, false);
        b.fill(w, cbb, 1, y, 7, 14, y, 7, block, block, false);
    }

    b.fill(w, cbb, 2, 1, 3, 2, 7, 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 3, 1, 2, 4, 7, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 3, 1, 5, 4, 7, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 13, 1, 3, 13, 7, 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 11, 1, 2, 12, 7, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 11, 1, 5, 12, 7, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 5, 1, 3, 5, 3, 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 10, 1, 3, 10, 3, 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 5, 7, 2, 10, 7, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 5, 5, 2, 5, 7, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 10, 5, 2, 10, 7, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 5, 5, 5, 5, 7, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 10, 5, 5, 10, 7, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.place(w, bs!("prismarine_bricks"), 6, 6, 2, cbb);
    b.place(w, bs!("prismarine_bricks"), 9, 6, 2, cbb);
    b.place(w, bs!("prismarine_bricks"), 6, 6, 5, cbb);
    b.place(w, bs!("prismarine_bricks"), 9, 6, 5, cbb);
    b.fill(w, cbb, 5, 4, 3, 6, 4, 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 9, 4, 3, 10, 4, 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.place(w, bs!("sea_lantern"), 5, 4, 2, cbb);
    b.place(w, bs!("sea_lantern"), 5, 4, 5, cbb);
    b.place(w, bs!("sea_lantern"), 10, 4, 2, cbb);
    b.place(w, bs!("sea_lantern"), 10, 4, 5, cbb);
    if c.g.open(west, SOUTH) {
        water_box(c, w, 3, 1, 0, 4, 2, 0);
    }

    if c.g.open(west, NORTH) {
        water_box(c, w, 3, 1, 7, 4, 2, 7);
    }

    if c.g.open(west, WEST) {
        water_box(c, w, 0, 1, 3, 0, 2, 4);
    }

    if c.g.open(east, SOUTH) {
        water_box(c, w, 11, 1, 0, 12, 2, 0);
    }

    if c.g.open(east, NORTH) {
        water_box(c, w, 11, 1, 7, 12, 2, 7);
    }

    if c.g.open(east, EAST) {
        water_box(c, w, 15, 1, 3, 15, 2, 4);
    }

    if c.g.open(west_up, SOUTH) {
        water_box(c, w, 3, 5, 0, 4, 6, 0);
    }

    if c.g.open(west_up, NORTH) {
        water_box(c, w, 3, 5, 7, 4, 6, 7);
    }

    if c.g.open(west_up, WEST) {
        water_box(c, w, 0, 5, 3, 0, 6, 4);
    }

    if c.g.open(east_up, SOUTH) {
        water_box(c, w, 11, 5, 0, 12, 6, 0);
    }

    if c.g.open(east_up, NORTH) {
        water_box(c, w, 11, 5, 7, 12, 6, 7);
    }

    if c.g.open(east_up, EAST) {
        water_box(c, w, 15, 5, 3, 15, 6, 4);
    }
}

/// `OceanMonumentDoubleYRoom.postProcess`.
fn double_y_room(c: &Cx, w: &mut Region, _r: &mut Random) {
    let (b, cbb) = (c.b, c.cbb);
    if c.g.index(c.d) / 25 > 0 {
        default_floor(c, w, 0, 0, c.g.open(c.d, DOWN));
    }

    let above = c.g.conn(c.d, UP);
    if c.g.none(above, UP) {
        fill_only(c, w, 1, 8, 1, 6, 8, 6, bs!("prismarine"));
    }

    b.fill(w, cbb, 0, 4, 0, 0, 4, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 7, 4, 0, 7, 4, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 4, 0, 6, 4, 0, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 4, 7, 6, 4, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 2, 4, 1, 2, 4, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 4, 2, 1, 4, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 5, 4, 1, 5, 4, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 6, 4, 2, 6, 4, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 2, 4, 5, 2, 4, 6, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 4, 5, 1, 4, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 5, 4, 5, 5, 4, 6, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 6, 4, 5, 6, 4, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    let mut definition = c.d;

    for y in (1..=5).step_by((4) as usize) {
        let z = 0;
        if c.g.open(definition, SOUTH) {
            b.fill(w, cbb, 2, y, z, 2, y + 2, z, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 5, y, z, 5, y + 2, z, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 3, y + 2, z, 4, y + 2, z, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        } else {
            b.fill(w, cbb, 0, y, z, 7, y + 2, z, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 0, y + 1, z, 7, y + 1, z, bs!("prismarine"), bs!("prismarine"), false);
        }

        let var13 = 7;
        if c.g.open(definition, NORTH) {
            b.fill(w, cbb, 2, y, var13, 2, y + 2, var13, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 5, y, var13, 5, y + 2, var13, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 3, y + 2, var13, 4, y + 2, var13, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        } else {
            b.fill(w, cbb, 0, y, var13, 7, y + 2, var13, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 0, y + 1, var13, 7, y + 1, var13, bs!("prismarine"), bs!("prismarine"), false);
        }

        let x = 0;
        if c.g.open(definition, WEST) {
            b.fill(w, cbb, x, y, 2, x, y + 2, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, x, y, 5, x, y + 2, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, x, y + 2, 3, x, y + 2, 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        } else {
            b.fill(w, cbb, x, y, 0, x, y + 2, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, x, y + 1, 0, x, y + 1, 7, bs!("prismarine"), bs!("prismarine"), false);
        }

        let var14 = 7;
        if c.g.open(definition, EAST) {
            b.fill(w, cbb, var14, y, 2, var14, y + 2, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, var14, y, 5, var14, y + 2, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, var14, y + 2, 3, var14, y + 2, 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        } else {
            b.fill(w, cbb, var14, y, 0, var14, y + 2, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, var14, y + 1, 0, var14, y + 1, 7, bs!("prismarine"), bs!("prismarine"), false);
        }

        definition = above;
    }
}

/// `OceanMonumentDoubleYZRoom.postProcess`.
fn double_yz_room(c: &Cx, w: &mut Region, _r: &mut Random) {
    let (b, cbb) = (c.b, c.cbb);
    let north = c.g.conn(c.d, NORTH);
    let south = c.d;
    let north_up = c.g.conn(north, UP);
    let south_up = c.g.conn(south, UP);
    if c.g.index(c.d) / 25 > 0 {
        default_floor(c, w, 0, 8, c.g.open(north, DOWN));
        default_floor(c, w, 0, 0, c.g.open(south, DOWN));
    }

    if c.g.none(south_up, UP) {
        fill_only(c, w, 1, 8, 1, 6, 8, 7, bs!("prismarine"));
    }

    if c.g.none(north_up, UP) {
        fill_only(c, w, 1, 8, 8, 6, 8, 14, bs!("prismarine"));
    }

    for y in 1..=7 {
        let mut block = bs!("prismarine_bricks");
        if y == 2 || y == 6 {
            block = bs!("prismarine");
        }

        b.fill(w, cbb, 0, y, 0, 0, y, 15, block, block, false);
        b.fill(w, cbb, 7, y, 0, 7, y, 15, block, block, false);
        b.fill(w, cbb, 1, y, 0, 6, y, 0, block, block, false);
        b.fill(w, cbb, 1, y, 15, 6, y, 15, block, block, false);
    }

    for y in 1..=7 {
        let mut block = bs!("dark_prismarine");
        if y == 2 || y == 6 {
            block = bs!("sea_lantern");
        }

        b.fill(w, cbb, 3, y, 7, 4, y, 8, block, block, false);
    }

    if c.g.open(south, SOUTH) {
        water_box(c, w, 3, 1, 0, 4, 2, 0);
    }

    if c.g.open(south, EAST) {
        water_box(c, w, 7, 1, 3, 7, 2, 4);
    }

    if c.g.open(south, WEST) {
        water_box(c, w, 0, 1, 3, 0, 2, 4);
    }

    if c.g.open(north, NORTH) {
        water_box(c, w, 3, 1, 15, 4, 2, 15);
    }

    if c.g.open(north, WEST) {
        water_box(c, w, 0, 1, 11, 0, 2, 12);
    }

    if c.g.open(north, EAST) {
        water_box(c, w, 7, 1, 11, 7, 2, 12);
    }

    if c.g.open(south_up, SOUTH) {
        water_box(c, w, 3, 5, 0, 4, 6, 0);
    }

    if c.g.open(south_up, EAST) {
        water_box(c, w, 7, 5, 3, 7, 6, 4);
        b.fill(w, cbb, 5, 4, 2, 6, 4, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 6, 1, 2, 6, 3, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 6, 1, 5, 6, 3, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    }

    if c.g.open(south_up, WEST) {
        water_box(c, w, 0, 5, 3, 0, 6, 4);
        b.fill(w, cbb, 1, 4, 2, 2, 4, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 1, 1, 2, 1, 3, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 1, 1, 5, 1, 3, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    }

    if c.g.open(north_up, NORTH) {
        water_box(c, w, 3, 5, 15, 4, 6, 15);
    }

    if c.g.open(north_up, WEST) {
        water_box(c, w, 0, 5, 11, 0, 6, 12);
        b.fill(w, cbb, 1, 4, 10, 2, 4, 13, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 1, 1, 10, 1, 3, 10, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 1, 1, 13, 1, 3, 13, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    }

    if c.g.open(north_up, EAST) {
        water_box(c, w, 7, 5, 11, 7, 6, 12);
        b.fill(w, cbb, 5, 4, 10, 6, 4, 13, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 6, 1, 10, 6, 3, 10, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 6, 1, 13, 6, 3, 13, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    }
}

/// `OceanMonumentDoubleZRoom.postProcess`.
fn double_z_room(c: &Cx, w: &mut Region, _r: &mut Random) {
    let (b, cbb) = (c.b, c.cbb);
    let north = c.g.conn(c.d, NORTH);
    let south = c.d;
    if c.g.index(c.d) / 25 > 0 {
        default_floor(c, w, 0, 8, c.g.open(north, DOWN));
        default_floor(c, w, 0, 0, c.g.open(south, DOWN));
    }

    if c.g.none(south, UP) {
        fill_only(c, w, 1, 4, 1, 6, 4, 7, bs!("prismarine"));
    }

    if c.g.none(north, UP) {
        fill_only(c, w, 1, 4, 8, 6, 4, 14, bs!("prismarine"));
    }

    b.fill(w, cbb, 0, 3, 0, 0, 3, 15, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 7, 3, 0, 7, 3, 15, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 3, 0, 7, 3, 0, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 3, 15, 6, 3, 15, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 0, 2, 0, 0, 2, 15, bs!("prismarine"), bs!("prismarine"), false);
    b.fill(w, cbb, 7, 2, 0, 7, 2, 15, bs!("prismarine"), bs!("prismarine"), false);
    b.fill(w, cbb, 1, 2, 0, 7, 2, 0, bs!("prismarine"), bs!("prismarine"), false);
    b.fill(w, cbb, 1, 2, 15, 6, 2, 15, bs!("prismarine"), bs!("prismarine"), false);
    b.fill(w, cbb, 0, 1, 0, 0, 1, 15, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 7, 1, 0, 7, 1, 15, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 1, 0, 7, 1, 0, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 1, 15, 6, 1, 15, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 1, 1, 1, 1, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 6, 1, 1, 6, 1, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 3, 1, 1, 3, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 6, 3, 1, 6, 3, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 1, 13, 1, 1, 14, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 6, 1, 13, 6, 1, 14, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 3, 13, 1, 3, 14, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 6, 3, 13, 6, 3, 14, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 2, 1, 6, 2, 3, 6, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 5, 1, 6, 5, 3, 6, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 2, 1, 9, 2, 3, 9, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 5, 1, 9, 5, 3, 9, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 3, 2, 6, 4, 2, 6, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 3, 2, 9, 4, 2, 9, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 2, 2, 7, 2, 2, 8, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 5, 2, 7, 5, 2, 8, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.place(w, bs!("sea_lantern"), 2, 2, 5, cbb);
    b.place(w, bs!("sea_lantern"), 5, 2, 5, cbb);
    b.place(w, bs!("sea_lantern"), 2, 2, 10, cbb);
    b.place(w, bs!("sea_lantern"), 5, 2, 10, cbb);
    b.place(w, bs!("prismarine_bricks"), 2, 3, 5, cbb);
    b.place(w, bs!("prismarine_bricks"), 5, 3, 5, cbb);
    b.place(w, bs!("prismarine_bricks"), 2, 3, 10, cbb);
    b.place(w, bs!("prismarine_bricks"), 5, 3, 10, cbb);
    if c.g.open(south, SOUTH) {
        water_box(c, w, 3, 1, 0, 4, 2, 0);
    }

    if c.g.open(south, EAST) {
        water_box(c, w, 7, 1, 3, 7, 2, 4);
    }

    if c.g.open(south, WEST) {
        water_box(c, w, 0, 1, 3, 0, 2, 4);
    }

    if c.g.open(north, NORTH) {
        water_box(c, w, 3, 1, 15, 4, 2, 15);
    }

    if c.g.open(north, WEST) {
        water_box(c, w, 0, 1, 11, 0, 2, 12);
    }

    if c.g.open(north, EAST) {
        water_box(c, w, 7, 1, 11, 7, 2, 12);
    }
}

/// `OceanMonumentEntryRoom.postProcess`.
fn entry_room(c: &Cx, w: &mut Region, _r: &mut Random) {
    let (b, cbb) = (c.b, c.cbb);
    b.fill(w, cbb, 0, 3, 0, 2, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 5, 3, 0, 7, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 0, 2, 0, 1, 2, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 6, 2, 0, 7, 2, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 0, 1, 0, 0, 1, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 7, 1, 0, 7, 1, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 0, 1, 7, 7, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 1, 0, 2, 3, 0, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 5, 1, 0, 6, 3, 0, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    if c.g.open(c.d, NORTH) {
        water_box(c, w, 3, 1, 7, 4, 2, 7);
    }

    if c.g.open(c.d, WEST) {
        water_box(c, w, 0, 1, 3, 1, 2, 4);
    }

    if c.g.open(c.d, EAST) {
        water_box(c, w, 6, 1, 3, 7, 2, 4);
    }
}

/// `OceanMonumentPenthouse.postProcess`.
fn penthouse(c: &Cx, w: &mut Region, _r: &mut Random) {
    let (b, cbb) = (c.b, c.cbb);
    b.fill(w, cbb, 2, -1, 2, 11, -1, 11, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 0, -1, 0, 1, -1, 11, bs!("prismarine"), bs!("prismarine"), false);
    b.fill(w, cbb, 12, -1, 0, 13, -1, 11, bs!("prismarine"), bs!("prismarine"), false);
    b.fill(w, cbb, 2, -1, 0, 11, -1, 1, bs!("prismarine"), bs!("prismarine"), false);
    b.fill(w, cbb, 2, -1, 12, 11, -1, 13, bs!("prismarine"), bs!("prismarine"), false);
    b.fill(w, cbb, 0, 0, 0, 0, 0, 13, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 13, 0, 0, 13, 0, 13, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 0, 0, 12, 0, 0, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 0, 13, 12, 0, 13, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);

    for i in (2..=11).step_by((3) as usize) {
        b.place(w, bs!("sea_lantern"), 0, 0, i, cbb);
        b.place(w, bs!("sea_lantern"), 13, 0, i, cbb);
        b.place(w, bs!("sea_lantern"), i, 0, 0, cbb);
    }

    b.fill(w, cbb, 2, 0, 3, 4, 0, 9, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 9, 0, 3, 11, 0, 9, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 4, 0, 9, 9, 0, 11, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.place(w, bs!("prismarine_bricks"), 5, 0, 8, cbb);
    b.place(w, bs!("prismarine_bricks"), 8, 0, 8, cbb);
    b.place(w, bs!("prismarine_bricks"), 10, 0, 10, cbb);
    b.place(w, bs!("prismarine_bricks"), 3, 0, 10, cbb);
    b.fill(w, cbb, 3, 0, 3, 3, 0, 7, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
    b.fill(w, cbb, 10, 0, 3, 10, 0, 7, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
    b.fill(w, cbb, 6, 0, 10, 7, 0, 10, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
    let mut x = 3;

    for _ in 0..2 {
        for z in (2..=8).step_by((3) as usize) {
            b.fill(w, cbb, x, 0, z, x, 2, z, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }

        x = 10;
    }

    b.fill(w, cbb, 5, 0, 10, 5, 2, 10, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 8, 0, 10, 8, 2, 10, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 6, -1, 7, 7, -1, 8, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
    water_box(c, w, 6, -1, 3, 7, -1, 4);
    spawn_elder(c, w, 6, 1, 6);
}

/// `OceanMonumentSimpleRoom.postProcess`.
fn simple_room(c: &Cx, w: &mut Region, r: &mut Random) {
    let (b, cbb) = (c.b, c.cbb);
    if c.g.index(c.d) / 25 > 0 {
        default_floor(c, w, 0, 0, c.g.open(c.d, DOWN));
    }

    if c.g.none(c.d, UP) {
        fill_only(c, w, 1, 4, 1, 6, 4, 6, bs!("prismarine"));
    }

    let center_pillar = c.design != 0 && r.next_bool() && !c.g.open(c.d, DOWN) && !c.g.open(c.d, UP) && c.g.count(c.d) > 1;
    if c.design == 0 {
        b.fill(w, cbb, 0, 1, 0, 2, 1, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 0, 3, 0, 2, 3, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 0, 2, 0, 0, 2, 2, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 1, 2, 0, 2, 2, 0, bs!("prismarine"), bs!("prismarine"), false);
        b.place(w, bs!("sea_lantern"), 1, 2, 1, cbb);
        b.fill(w, cbb, 5, 1, 0, 7, 1, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 5, 3, 0, 7, 3, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 7, 2, 0, 7, 2, 2, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 5, 2, 0, 6, 2, 0, bs!("prismarine"), bs!("prismarine"), false);
        b.place(w, bs!("sea_lantern"), 6, 2, 1, cbb);
        b.fill(w, cbb, 0, 1, 5, 2, 1, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 0, 3, 5, 2, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 0, 2, 5, 0, 2, 7, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 1, 2, 7, 2, 2, 7, bs!("prismarine"), bs!("prismarine"), false);
        b.place(w, bs!("sea_lantern"), 1, 2, 6, cbb);
        b.fill(w, cbb, 5, 1, 5, 7, 1, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 5, 3, 5, 7, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 7, 2, 5, 7, 2, 7, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 5, 2, 7, 6, 2, 7, bs!("prismarine"), bs!("prismarine"), false);
        b.place(w, bs!("sea_lantern"), 6, 2, 6, cbb);
        if c.g.open(c.d, SOUTH) {
            b.fill(w, cbb, 3, 3, 0, 4, 3, 0, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        } else {
            b.fill(w, cbb, 3, 3, 0, 4, 3, 1, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 3, 2, 0, 4, 2, 0, bs!("prismarine"), bs!("prismarine"), false);
            b.fill(w, cbb, 3, 1, 0, 4, 1, 1, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }

        if c.g.open(c.d, NORTH) {
            b.fill(w, cbb, 3, 3, 7, 4, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        } else {
            b.fill(w, cbb, 3, 3, 6, 4, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 3, 2, 7, 4, 2, 7, bs!("prismarine"), bs!("prismarine"), false);
            b.fill(w, cbb, 3, 1, 6, 4, 1, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }

        if c.g.open(c.d, WEST) {
            b.fill(w, cbb, 0, 3, 3, 0, 3, 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        } else {
            b.fill(w, cbb, 0, 3, 3, 1, 3, 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 0, 2, 3, 0, 2, 4, bs!("prismarine"), bs!("prismarine"), false);
            b.fill(w, cbb, 0, 1, 3, 1, 1, 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }

        if c.g.open(c.d, EAST) {
            b.fill(w, cbb, 7, 3, 3, 7, 3, 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        } else {
            b.fill(w, cbb, 6, 3, 3, 7, 3, 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 7, 2, 3, 7, 2, 4, bs!("prismarine"), bs!("prismarine"), false);
            b.fill(w, cbb, 6, 1, 3, 7, 1, 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }
    } else if c.design == 1 {
        b.fill(w, cbb, 2, 1, 2, 2, 3, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 2, 1, 5, 2, 3, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 5, 1, 5, 5, 3, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 5, 1, 2, 5, 3, 2, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.place(w, bs!("sea_lantern"), 2, 2, 2, cbb);
        b.place(w, bs!("sea_lantern"), 2, 2, 5, cbb);
        b.place(w, bs!("sea_lantern"), 5, 2, 5, cbb);
        b.place(w, bs!("sea_lantern"), 5, 2, 2, cbb);
        b.fill(w, cbb, 0, 1, 0, 1, 3, 0, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 0, 1, 1, 0, 3, 1, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 0, 1, 7, 1, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 0, 1, 6, 0, 3, 6, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 6, 1, 7, 7, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 7, 1, 6, 7, 3, 6, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 6, 1, 0, 7, 3, 0, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 7, 1, 1, 7, 3, 1, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.place(w, bs!("prismarine"), 1, 2, 0, cbb);
        b.place(w, bs!("prismarine"), 0, 2, 1, cbb);
        b.place(w, bs!("prismarine"), 1, 2, 7, cbb);
        b.place(w, bs!("prismarine"), 0, 2, 6, cbb);
        b.place(w, bs!("prismarine"), 6, 2, 7, cbb);
        b.place(w, bs!("prismarine"), 7, 2, 6, cbb);
        b.place(w, bs!("prismarine"), 6, 2, 0, cbb);
        b.place(w, bs!("prismarine"), 7, 2, 1, cbb);
        if !c.g.open(c.d, SOUTH) {
            b.fill(w, cbb, 1, 3, 0, 6, 3, 0, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 1, 2, 0, 6, 2, 0, bs!("prismarine"), bs!("prismarine"), false);
            b.fill(w, cbb, 1, 1, 0, 6, 1, 0, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }

        if !c.g.open(c.d, NORTH) {
            b.fill(w, cbb, 1, 3, 7, 6, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 1, 2, 7, 6, 2, 7, bs!("prismarine"), bs!("prismarine"), false);
            b.fill(w, cbb, 1, 1, 7, 6, 1, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }

        if !c.g.open(c.d, WEST) {
            b.fill(w, cbb, 0, 3, 1, 0, 3, 6, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 0, 2, 1, 0, 2, 6, bs!("prismarine"), bs!("prismarine"), false);
            b.fill(w, cbb, 0, 1, 1, 0, 1, 6, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }

        if !c.g.open(c.d, EAST) {
            b.fill(w, cbb, 7, 3, 1, 7, 3, 6, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, 7, 2, 1, 7, 2, 6, bs!("prismarine"), bs!("prismarine"), false);
            b.fill(w, cbb, 7, 1, 1, 7, 1, 6, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }
    } else if c.design == 2 {
        b.fill(w, cbb, 0, 1, 0, 0, 1, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 7, 1, 0, 7, 1, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 1, 1, 0, 6, 1, 0, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 1, 1, 7, 6, 1, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 0, 2, 0, 0, 2, 7, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
        b.fill(w, cbb, 7, 2, 0, 7, 2, 7, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
        b.fill(w, cbb, 1, 2, 0, 6, 2, 0, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
        b.fill(w, cbb, 1, 2, 7, 6, 2, 7, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
        b.fill(w, cbb, 0, 3, 0, 0, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 7, 3, 0, 7, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 1, 3, 0, 6, 3, 0, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 1, 3, 7, 6, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 0, 1, 3, 0, 2, 4, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
        b.fill(w, cbb, 7, 1, 3, 7, 2, 4, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
        b.fill(w, cbb, 3, 1, 0, 4, 2, 0, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
        b.fill(w, cbb, 3, 1, 7, 4, 2, 7, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
        if c.g.open(c.d, SOUTH) {
            water_box(c, w, 3, 1, 0, 4, 2, 0);
        }

        if c.g.open(c.d, NORTH) {
            water_box(c, w, 3, 1, 7, 4, 2, 7);
        }

        if c.g.open(c.d, WEST) {
            water_box(c, w, 0, 1, 3, 0, 2, 4);
        }

        if c.g.open(c.d, EAST) {
            water_box(c, w, 7, 1, 3, 7, 2, 4);
        }
    }

    if center_pillar {
        b.fill(w, cbb, 3, 1, 3, 4, 1, 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 3, 2, 3, 4, 2, 4, bs!("prismarine"), bs!("prismarine"), false);
        b.fill(w, cbb, 3, 3, 3, 4, 3, 4, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    }
}

/// `OceanMonumentSimpleTopRoom.postProcess`.
fn simple_top_room(c: &Cx, w: &mut Region, r: &mut Random) {
    let (b, cbb) = (c.b, c.cbb);
    if c.g.index(c.d) / 25 > 0 {
        default_floor(c, w, 0, 0, c.g.open(c.d, DOWN));
    }

    if c.g.none(c.d, UP) {
        fill_only(c, w, 1, 4, 1, 6, 4, 6, bs!("prismarine"));
    }

    for x in 1..=6 {
        for z in 1..=6 {
            if r.next_int_bound(3) != 0 {
                let y0 = 2 + if r.next_int_bound(4) == 0 { 0 } else { 1 };
                let wet_sponge = bs!("wet_sponge");
                b.fill(w, cbb, x, y0, z, x, 3, z, wet_sponge, wet_sponge, false);
            }
        }
    }

    b.fill(w, cbb, 0, 1, 0, 0, 1, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 7, 1, 0, 7, 1, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 1, 0, 6, 1, 0, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 1, 7, 6, 1, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 0, 2, 0, 0, 2, 7, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
    b.fill(w, cbb, 7, 2, 0, 7, 2, 7, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
    b.fill(w, cbb, 1, 2, 0, 6, 2, 0, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
    b.fill(w, cbb, 1, 2, 7, 6, 2, 7, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
    b.fill(w, cbb, 0, 3, 0, 0, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 7, 3, 0, 7, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 3, 0, 6, 3, 0, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 1, 3, 7, 6, 3, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
    b.fill(w, cbb, 0, 1, 3, 0, 2, 4, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
    b.fill(w, cbb, 7, 1, 3, 7, 2, 4, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
    b.fill(w, cbb, 3, 1, 0, 4, 2, 0, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
    b.fill(w, cbb, 3, 1, 7, 4, 2, 7, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
    if c.g.open(c.d, SOUTH) {
        water_box(c, w, 3, 1, 0, 4, 2, 0);
    }
}

/// `OceanMonumentWingRoom.postProcess`.
fn wing_room(c: &Cx, w: &mut Region, _r: &mut Random) {
    let (b, cbb) = (c.b, c.cbb);
    if c.design == 0 {
        for i in 0..4 {
            b.fill(w, cbb, 10 - i, 3 - i, 20 - i, 12 + i, 3 - i, 20, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        }

        b.fill(w, cbb, 7, 0, 6, 15, 0, 16, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 6, 0, 6, 6, 3, 20, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 16, 0, 6, 16, 3, 20, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 7, 1, 7, 7, 1, 20, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 15, 1, 7, 15, 1, 20, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 7, 1, 6, 9, 3, 6, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 13, 1, 6, 15, 3, 6, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 8, 1, 7, 9, 1, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 13, 1, 7, 14, 1, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 9, 0, 5, 13, 0, 5, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 10, 0, 7, 12, 0, 7, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
        b.fill(w, cbb, 8, 0, 10, 8, 0, 12, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
        b.fill(w, cbb, 14, 0, 10, 14, 0, 12, bs!("dark_prismarine"), bs!("dark_prismarine"), false);

        for z in (7..=18).rev().step_by(3) {
            b.place(w, bs!("sea_lantern"), 6, 3, z, cbb);
            b.place(w, bs!("sea_lantern"), 16, 3, z, cbb);
        }

        b.place(w, bs!("sea_lantern"), 10, 0, 10, cbb);
        b.place(w, bs!("sea_lantern"), 12, 0, 10, cbb);
        b.place(w, bs!("sea_lantern"), 10, 0, 12, cbb);
        b.place(w, bs!("sea_lantern"), 12, 0, 12, cbb);
        b.place(w, bs!("sea_lantern"), 8, 3, 6, cbb);
        b.place(w, bs!("sea_lantern"), 14, 3, 6, cbb);
        b.place(w, bs!("prismarine_bricks"), 4, 2, 4, cbb);
        b.place(w, bs!("sea_lantern"), 4, 1, 4, cbb);
        b.place(w, bs!("prismarine_bricks"), 4, 0, 4, cbb);
        b.place(w, bs!("prismarine_bricks"), 18, 2, 4, cbb);
        b.place(w, bs!("sea_lantern"), 18, 1, 4, cbb);
        b.place(w, bs!("prismarine_bricks"), 18, 0, 4, cbb);
        b.place(w, bs!("prismarine_bricks"), 4, 2, 18, cbb);
        b.place(w, bs!("sea_lantern"), 4, 1, 18, cbb);
        b.place(w, bs!("prismarine_bricks"), 4, 0, 18, cbb);
        b.place(w, bs!("prismarine_bricks"), 18, 2, 18, cbb);
        b.place(w, bs!("sea_lantern"), 18, 1, 18, cbb);
        b.place(w, bs!("prismarine_bricks"), 18, 0, 18, cbb);
        b.place(w, bs!("prismarine_bricks"), 9, 7, 20, cbb);
        b.place(w, bs!("prismarine_bricks"), 13, 7, 20, cbb);
        b.fill(w, cbb, 6, 0, 21, 7, 4, 21, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 15, 0, 21, 16, 4, 21, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        spawn_elder(c, w, 11, 2, 16);
    } else if c.design == 1 {
        b.fill(w, cbb, 9, 3, 18, 13, 3, 20, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 9, 0, 18, 9, 2, 18, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        b.fill(w, cbb, 13, 0, 18, 13, 2, 18, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        let mut x = 9;

        for _ in 0..2 {
            b.place(w, bs!("prismarine_bricks"), x, 6, 20, cbb);
            b.place(w, bs!("sea_lantern"), x, 5, 20, cbb);
            b.place(w, bs!("prismarine_bricks"), x, 4, 20, cbb);
            x = 13;
        }

        b.fill(w, cbb, 7, 3, 7, 15, 3, 14, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
        let mut var14 = 10;

        for _ in 0..2 {
            b.fill(w, cbb, var14, 0, 10, var14, 6, 10, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, var14, 0, 12, var14, 6, 12, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.place(w, bs!("sea_lantern"), var14, 0, 10, cbb);
            b.place(w, bs!("sea_lantern"), var14, 0, 12, cbb);
            b.place(w, bs!("sea_lantern"), var14, 4, 10, cbb);
            b.place(w, bs!("sea_lantern"), var14, 4, 12, cbb);
            var14 = 12;
        }

        var14 = 8;

        for _ in 0..2 {
            b.fill(w, cbb, var14, 0, 7, var14, 2, 7, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            b.fill(w, cbb, var14, 0, 14, var14, 2, 14, bs!("prismarine_bricks"), bs!("prismarine_bricks"), false);
            var14 = 14;
        }

        b.fill(w, cbb, 8, 3, 8, 8, 3, 13, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
        b.fill(w, cbb, 14, 3, 8, 14, 3, 13, bs!("dark_prismarine"), bs!("dark_prismarine"), false);
        spawn_elder(c, w, 11, 5, 13);
    }
}
