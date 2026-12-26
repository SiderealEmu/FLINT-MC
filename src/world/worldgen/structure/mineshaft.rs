//! Mineshafts (`MineshaftStructure`, `MineshaftPieces`): a room with corridors, crossings
//! and stairs branching off it, at most 8 deep and 80 blocks out.

use super::piece::{PieceBase, bs};
use super::{BoundingBox, Gc, Piece};
use crate::data::reloaded::Reloaded;
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::feature::level::{Dir, P, Region, block_name, block_of, facts, is_air, liquid, solid_render, with_prop};
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::terrain::Generator;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    Normal,
    Mesa,
}

impl Ty {
    fn wood(self) -> u16 {
        if self == Ty::Mesa { bs!("dark_oak_log") } else { bs!("oak_log") }
    }
    fn planks(self) -> u16 {
        if self == Ty::Mesa { bs!("dark_oak_planks") } else { bs!("oak_planks") }
    }
    fn fence(self) -> u16 {
        if self == Ty::Mesa { bs!("dark_oak_fence") } else { bs!("oak_fence") }
    }
}

#[derive(Clone, Debug)]
enum Kind {
    Corridor { has_rails: bool, spider: bool, placed_spider: bool, sections: i32 },
    Crossing { direction: Option<Dir>, two_floored: bool },
    Room { entrances: Vec<BoundingBox> },
    Stairs,
}

pub struct MPiece {
    b: PieceBase,
    ty: Ty,
    kind: Kind,
}

pub fn generate(gc: &mut Gc) -> Option<Vec<Box<dyn Piece>>> {
    let ty = if gc.def.json.get("mineshaft_type").and_then(|t| t.as_str()) == Some("mesa") { Ty::Mesa } else { Ty::Normal };
    gc.random.next_double();
    let (cx, cz) = (gc.cx, gc.cz);
    let mut pieces: Vec<MPiece> = Vec::new();
    let room_bb = {
        let r = &mut gc.random;
        let (west, north) = (cx * 16 + 2, cz * 16 + 2);
        let x1 = west + 7 + r.next_int_bound(6);
        let y1 = 54 + r.next_int_bound(6);
        let z1 = north + 7 + r.next_int_bound(6);
        BoundingBox::new(west, 50, north, x1, y1, z1)
    };
    pieces.push(MPiece { b: PieceBase::new("msroom", 0, room_bb), ty, kind: Kind::Room { entrances: Vec::new() } });
    let start = Start { min_x: room_bb.min_x, min_z: room_bb.min_z, ty };
    add_children(0, &start, &mut pieces, &mut gc.random);
    let sea_level = gc.g.settings.sea_level;
    let bb = BoundingBox::encapsulating(pieces.iter().map(|p| p.b.bb)).unwrap();
    let dy = if ty == Ty::Mesa {
        let c = bb.center();
        let surface = gc.first_free_height(c.x, c.z, crate::world::worldgen::feature::level::Hm::WorldSurfaceWg);
        let target = if surface <= sea_level { sea_level } else { gc.random.next_int_bound(surface - sea_level + 1) + sea_level };
        target - c.y
    } else {
        // StructurePiecesBuilder.moveBelowSeaLevel(seaLevel, minY, random, 10)
        let max_y = sea_level - 10;
        let mut y1 = bb.y_span() + gc.g.settings.own_min_y + 1;
        if y1 < max_y {
            y1 += gc.random.next_int_bound(max_y - y1);
        }
        y1 - bb.max_y
    };
    for p in pieces.iter_mut() {
        p.move_by(dy);
    }
    let start_pos = P::new(cx * 16 + 8, 50 + dy, cz * 16);
    if !gc.is_valid_biome(start_pos) {
        return None;
    }
    Some(pieces.into_iter().map(|p| Box::new(p) as Box<dyn Piece>).collect())
}

struct Start {
    min_x: i32,
    min_z: i32,
    ty: Ty,
}

fn collides(pieces: &[MPiece], bb: &BoundingBox) -> bool {
    pieces.iter().any(|p| p.b.bb.intersects(bb))
}

/// `createRandomShaftPiece`.
fn random_shaft_piece(pieces: &[MPiece], r: &mut Random, x: i32, y: i32, z: i32, d: Dir, depth: i32, ty: Ty) -> Option<MPiece> {
    let sel = r.next_int_bound(100);
    if sel >= 80 {
        // MineShaftCrossing.findCrossing
        let y1 = if r.next_int_bound(4) == 0 { 6 } else { 2 };
        let bb = match d {
            Dir::South => BoundingBox::new(-1, 0, 0, 3, y1, 4),
            Dir::West => BoundingBox::new(-4, 0, -1, 0, y1, 3),
            Dir::East => BoundingBox::new(0, 0, -1, 4, y1, 3),
            _ => BoundingBox::new(-1, 0, -4, 3, y1, 0),
        }
        .moved(x, y, z);
        if collides(pieces, &bb) {
            return None;
        }
        let two_floored = bb.y_span() > 3;
        Some(MPiece { b: PieceBase::new("mscrossing", depth, bb), ty, kind: Kind::Crossing { direction: Some(d), two_floored } })
    } else if sel >= 70 {
        let bb = match d {
            Dir::South => BoundingBox::new(0, -5, 0, 2, 2, 8),
            Dir::West => BoundingBox::new(-8, -5, 0, 0, 2, 2),
            Dir::East => BoundingBox::new(0, -5, 0, 8, 2, 2),
            _ => BoundingBox::new(0, -5, -8, 2, 2, 0),
        }
        .moved(x, y, z);
        if collides(pieces, &bb) {
            return None;
        }
        let mut b = PieceBase::new("msstairs", depth, bb);
        b.set_orientation(Some(d));
        Some(MPiece { b, ty, kind: Kind::Stairs })
    } else {
        // MineShaftCorridor.findCorridorSize
        let mut len = r.next_int_bound(3) + 2;
        while len > 0 {
            let l = len * 5;
            let bb = match d {
                Dir::South => BoundingBox::new(0, 0, 0, 2, 2, l - 1),
                Dir::West => BoundingBox::new(-(l - 1), 0, 0, 0, 2, 2),
                Dir::East => BoundingBox::new(0, 0, 0, l - 1, 2, 2),
                _ => BoundingBox::new(0, 0, -(l - 1), 2, 2, 0),
            }
            .moved(x, y, z);
            if !collides(pieces, &bb) {
                let mut b = PieceBase::new("mscorridor", depth, bb);
                b.set_orientation(Some(d));
                let has_rails = r.next_int_bound(3) == 0;
                let spider = !has_rails && r.next_int_bound(23) == 0;
                let sections = if matches!(d, Dir::North | Dir::South) { bb.z_span() / 5 } else { bb.x_span() / 5 };
                return Some(MPiece { b, ty, kind: Kind::Corridor { has_rails, spider, placed_spider: false, sections } });
            }
            len -= 1;
        }
        None
    }
}

/// `generateAndAddPiece`: the new piece's index.
#[allow(clippy::too_many_arguments)]
fn generate_and_add(start: &Start, pieces: &mut Vec<MPiece>, r: &mut Random, x: i32, y: i32, z: i32, d: Dir, depth: i32) -> Option<usize> {
    if depth > 8 {
        return None;
    }
    if (x - start.min_x).abs() > 80 || (z - start.min_z).abs() > 80 {
        return None;
    }
    let p = random_shaft_piece(pieces, r, x, y, z, d, depth + 1, start.ty)?;
    pieces.push(p);
    let i = pieces.len() - 1;
    add_children(i, start, pieces, r);
    Some(i)
}

fn add_children(i: usize, start: &Start, pieces: &mut Vec<MPiece>, r: &mut Random) {
    let bb = pieces[i].b.bb;
    let depth = pieces[i].b.gen_depth;
    match pieces[i].kind.clone() {
        Kind::Corridor { .. } => {
            let end = r.next_int_bound(4);
            let o = pieces[i].b.orientation();
            if let Some(o) = o {
                let y = |r: &mut Random| bb.min_y - 1 + r.next_int_bound(3);
                match o {
                    Dir::South => {
                        if end <= 1 {
                            let yy = y(r);
                            generate_and_add(start, pieces, r, bb.min_x, yy, bb.max_z + 1, o, depth);
                        } else if end == 2 {
                            let yy = y(r);
                            generate_and_add(start, pieces, r, bb.min_x - 1, yy, bb.max_z - 3, Dir::West, depth);
                        } else {
                            let yy = y(r);
                            generate_and_add(start, pieces, r, bb.max_x + 1, yy, bb.max_z - 3, Dir::East, depth);
                        }
                    }
                    Dir::West => {
                        if end <= 1 {
                            let yy = y(r);
                            generate_and_add(start, pieces, r, bb.min_x - 1, yy, bb.min_z, o, depth);
                        } else if end == 2 {
                            let yy = y(r);
                            generate_and_add(start, pieces, r, bb.min_x, yy, bb.min_z - 1, Dir::North, depth);
                        } else {
                            let yy = y(r);
                            generate_and_add(start, pieces, r, bb.min_x, yy, bb.max_z + 1, Dir::South, depth);
                        }
                    }
                    Dir::East => {
                        if end <= 1 {
                            let yy = y(r);
                            generate_and_add(start, pieces, r, bb.max_x + 1, yy, bb.min_z, o, depth);
                        } else if end == 2 {
                            let yy = y(r);
                            generate_and_add(start, pieces, r, bb.max_x - 3, yy, bb.min_z - 1, Dir::North, depth);
                        } else {
                            let yy = y(r);
                            generate_and_add(start, pieces, r, bb.max_x - 3, yy, bb.max_z + 1, Dir::South, depth);
                        }
                    }
                    _ => {
                        if end <= 1 {
                            let yy = y(r);
                            generate_and_add(start, pieces, r, bb.min_x, yy, bb.min_z - 1, o, depth);
                        } else if end == 2 {
                            let yy = y(r);
                            generate_and_add(start, pieces, r, bb.min_x - 1, yy, bb.min_z, Dir::West, depth);
                        } else {
                            let yy = y(r);
                            generate_and_add(start, pieces, r, bb.max_x + 1, yy, bb.min_z, Dir::East, depth);
                        }
                    }
                }
            }
            if depth < 8 {
                if o != Some(Dir::North) && o != Some(Dir::South) {
                    let mut x = bb.min_x + 3;
                    while x + 3 <= bb.max_x {
                        let sel = r.next_int_bound(5);
                        if sel == 0 {
                            generate_and_add(start, pieces, r, x, bb.min_y, bb.min_z - 1, Dir::North, depth + 1);
                        } else if sel == 1 {
                            generate_and_add(start, pieces, r, x, bb.min_y, bb.max_z + 1, Dir::South, depth + 1);
                        }
                        x += 5;
                    }
                } else {
                    let mut z = bb.min_z + 3;
                    while z + 3 <= bb.max_z {
                        let sel = r.next_int_bound(5);
                        if sel == 0 {
                            generate_and_add(start, pieces, r, bb.min_x - 1, bb.min_y, z, Dir::West, depth + 1);
                        } else if sel == 1 {
                            generate_and_add(start, pieces, r, bb.max_x + 1, bb.min_y, z, Dir::East, depth + 1);
                        }
                        z += 5;
                    }
                }
            }
        }
        Kind::Crossing { direction, two_floored } => {
            let (n, s, wst, e) = (
                (bb.min_x + 1, bb.min_y, bb.min_z - 1, Dir::North),
                (bb.min_x + 1, bb.min_y, bb.max_z + 1, Dir::South),
                (bb.min_x - 1, bb.min_y, bb.min_z + 1, Dir::West),
                (bb.max_x + 1, bb.min_y, bb.min_z + 1, Dir::East),
            );
            let order = match direction {
                Some(Dir::South) => [s, wst, e],
                Some(Dir::West) => [n, s, wst],
                Some(Dir::East) => [n, s, e],
                _ => [n, wst, e],
            };
            for (x, y, z, d) in order {
                generate_and_add(start, pieces, r, x, y, z, d, depth);
            }
            if two_floored {
                let y = bb.min_y + 3 + 1;
                if r.next_bool() {
                    generate_and_add(start, pieces, r, bb.min_x + 1, y, bb.min_z - 1, Dir::North, depth);
                }
                if r.next_bool() {
                    generate_and_add(start, pieces, r, bb.min_x - 1, y, bb.min_z + 1, Dir::West, depth);
                }
                if r.next_bool() {
                    generate_and_add(start, pieces, r, bb.max_x + 1, y, bb.min_z + 1, Dir::East, depth);
                }
                if r.next_bool() {
                    generate_and_add(start, pieces, r, bb.min_x + 1, y, bb.max_z + 1, Dir::South, depth);
                }
            }
        }
        Kind::Room { .. } => {
            let height_space = (bb.y_span() - 3 - 1).max(1);
            let mut add = |pieces: &mut Vec<MPiece>, e: BoundingBox| {
                if let Kind::Room { entrances } = &mut pieces[i].kind {
                    entrances.push(e);
                }
            };
            let mut pos = 0;
            while pos < bb.x_span() {
                pos += r.next_int_bound(bb.x_span());
                if pos + 3 > bb.x_span() {
                    break;
                }
                let y = bb.min_y + r.next_int_bound(height_space) + 1;
                if let Some(c) = generate_and_add(start, pieces, r, bb.min_x + pos, y, bb.min_z - 1, Dir::North, depth) {
                    let cb = pieces[c].b.bb;
                    add(pieces, BoundingBox::new(cb.min_x, cb.min_y, bb.min_z, cb.max_x, cb.max_y, bb.min_z + 1));
                }
                pos += 4;
            }
            pos = 0;
            while pos < bb.x_span() {
                pos += r.next_int_bound(bb.x_span());
                if pos + 3 > bb.x_span() {
                    break;
                }
                let y = bb.min_y + r.next_int_bound(height_space) + 1;
                if let Some(c) = generate_and_add(start, pieces, r, bb.min_x + pos, y, bb.max_z + 1, Dir::South, depth) {
                    let cb = pieces[c].b.bb;
                    add(pieces, BoundingBox::new(cb.min_x, cb.min_y, bb.max_z - 1, cb.max_x, cb.max_y, bb.max_z));
                }
                pos += 4;
            }
            pos = 0;
            while pos < bb.z_span() {
                pos += r.next_int_bound(bb.z_span());
                if pos + 3 > bb.z_span() {
                    break;
                }
                let y = bb.min_y + r.next_int_bound(height_space) + 1;
                if let Some(c) = generate_and_add(start, pieces, r, bb.min_x - 1, y, bb.min_z + pos, Dir::West, depth) {
                    let cb = pieces[c].b.bb;
                    add(pieces, BoundingBox::new(bb.min_x, cb.min_y, cb.min_z, bb.min_x + 1, cb.max_y, cb.max_z));
                }
                pos += 4;
            }
            pos = 0;
            while pos < bb.z_span() {
                pos += r.next_int_bound(bb.z_span());
                if pos + 3 > bb.z_span() {
                    break;
                }
                let y = bb.min_y + r.next_int_bound(height_space) + 1;
                if let Some(c) = generate_and_add(start, pieces, r, bb.max_x + 1, y, bb.min_z + pos, Dir::East, depth) {
                    let cb = pieces[c].b.bb;
                    add(pieces, BoundingBox::new(bb.max_x - 1, cb.min_y, cb.min_z, bb.max_x, cb.max_y, cb.max_z));
                }
                pos += 4;
            }
        }
        Kind::Stairs => match pieces[i].b.orientation() {
            Some(Dir::South) => {
                generate_and_add(start, pieces, r, bb.min_x, bb.min_y, bb.max_z + 1, Dir::South, depth);
            }
            Some(Dir::West) => {
                generate_and_add(start, pieces, r, bb.min_x - 1, bb.min_y, bb.min_z, Dir::West, depth);
            }
            Some(Dir::East) => {
                generate_and_add(start, pieces, r, bb.max_x + 1, bb.min_y, bb.min_z, Dir::East, depth);
            }
            Some(_) => {
                generate_and_add(start, pieces, r, bb.min_x, bb.min_y, bb.min_z - 1, Dir::North, depth);
            }
            None => {}
        },
    }
}

fn cave_air() -> u16 {
    bs!("cave_air")
}

impl MPiece {
    fn move_by(&mut self, dy: i32) {
        self.b.bb.move_by(0, dy, 0);
        if let Kind::Room { entrances } = &mut self.kind {
            for e in entrances {
                e.move_by(0, dy, 0);
            }
        }
    }

    /// `placeBlock` with `MineShaftPiece.canBeReplaced`: never over the shaft's own wood.
    fn put(&self, w: &mut Region, s: u16, x: i32, y: i32, z: i32, cbb: &BoundingBox) {
        let ty = self.ty;
        let b = &self.b;
        b.place_if(w, s, x, y, z, cbb, |w, x, y, z| {
            let st = block_of(b.get(w, x, y, z, cbb));
            st != block_of(ty.planks()) && st != block_of(ty.wood()) && st != block_of(ty.fence()) && st != block_of(bs!("iron_chain"))
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn fill(&self, w: &mut Region, cbb: &BoundingBox, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, edge: u16, fill: u16) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    let inner = y != y0 && y != y1 && x != x0 && x != x1 && z != z0 && z != z1;
                    self.put(w, if inner { fill } else { edge }, x, y, z, cbb);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn maybe_fill(
        &self,
        w: &mut Region,
        cbb: &BoundingBox,
        r: &mut Random,
        prob: f32,
        x0: i32,
        y0: i32,
        z0: i32,
        x1: i32,
        y1: i32,
        z1: i32,
        edge: u16,
        fill: u16,
        inside: bool,
    ) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if r.next_float() <= prob && (!inside || self.b.is_interior(w, x, y, z, cbb)) {
                        let inner = y != y0 && y != y1 && x != x0 && x != x1 && z != z0 && z != z1;
                        self.put(w, if inner { fill } else { edge }, x, y, z, cbb);
                    }
                }
            }
        }
    }

    fn maybe_put(&self, w: &mut Region, cbb: &BoundingBox, r: &mut Random, prob: f32, x: i32, y: i32, z: i32, s: u16) {
        if r.next_float() < prob {
            self.put(w, s, x, y, z, cbb);
        }
    }

    /// `isInInvalidLocation`: blocking biomes or liquid around the piece.
    fn invalid_location(&self, w: &Region, cbb: &BoundingBox) -> bool {
        let bb = &self.b.bb;
        let x0 = (bb.min_x - 1).max(cbb.min_x);
        let y0 = (bb.min_y - 1).max(cbb.min_y);
        let z0 = (bb.min_z - 1).max(cbb.min_z);
        let x1 = (bb.max_x + 1).min(cbb.max_x);
        let y1 = (bb.max_y + 1).min(cbb.max_y);
        let z1 = (bb.max_z + 1).min(cbb.max_z);
        let mid = P::new((x0 + x1) / 2, (y0 + y1) / 2, (z0 + z1) / 2);
        static BLOCKING: Reloaded<super::BiomeSet> = Reloaded::new();
        let blocking = BLOCKING.get_or_init(|| super::BiomeSet::parse(&serde_json::Value::String("#minecraft:mineshaft_blocking".into())));
        if blocking.contains(w.biome(mid)) {
            return true;
        }
        let lq = |x, y, z| liquid(w.get(P::new(x, y, z)));
        for x in x0..=x1 {
            for z in z0..=z1 {
                if lq(x, y0, z) || lq(x, y1, z) {
                    return true;
                }
            }
        }
        for x in x0..=x1 {
            for y in y0..=y1 {
                if lq(x, y, z0) || lq(x, y, z1) {
                    return true;
                }
            }
        }
        for z in z0..=z1 {
            for y in y0..=y1 {
                if lq(x0, y, z) || lq(x1, y, z) {
                    return true;
                }
            }
        }
        false
    }

    /// `setPlanksBlock`.
    fn set_planks(&self, w: &mut Region, cbb: &BoundingBox, planks: u16, x: i32, y: i32, z: i32) {
        if self.b.is_interior(w, x, y, z, cbb) {
            let p = self.b.world_pos(x, y, z);
            if !facts().sturdy(w.get(p), Dir::Up) {
                w.set2(p, planks);
            }
        }
    }

    fn is_supporting_box(&self, w: &Region, cbb: &BoundingBox, x0: i32, x1: i32, y1: i32, z0: i32) -> bool {
        (x0..=x1).all(|x| !is_air(self.b.get(w, x, y1 + 1, z0, cbb)))
    }

    #[allow(clippy::too_many_arguments)]
    fn place_support(&self, w: &mut Region, cbb: &BoundingBox, x0: i32, y0: i32, z: i32, y1: i32, x1: i32, r: &mut Random) {
        if !self.is_supporting_box(w, cbb, x0, x1, y1, z) {
            return;
        }
        let planks = self.ty.planks();
        let fence = self.ty.fence();
        let air = cave_air();
        self.fill(w, cbb, x0, y0, z, x0, y1 - 1, z, with_prop(fence, "west", "true"), air);
        self.fill(w, cbb, x1, y0, z, x1, y1 - 1, z, with_prop(fence, "east", "true"), air);
        if r.next_int_bound(4) == 0 {
            self.fill(w, cbb, x0, y1, z, x0, y1, z, planks, air);
            self.fill(w, cbb, x1, y1, z, x1, y1, z, planks, air);
        } else {
            self.fill(w, cbb, x0, y1, z, x1, y1, z, planks, air);
            self.maybe_put(w, cbb, r, 0.05, x0 + 1, y1, z - 1, bs!("wall_torch[facing=south]"));
            self.maybe_put(w, cbb, r, 0.05, x0 + 1, y1, z + 1, bs!("wall_torch[facing=north]"));
        }
    }

    fn maybe_cobweb(&self, w: &mut Region, cbb: &BoundingBox, r: &mut Random, prob: f32, x: i32, y: i32, z: i32) {
        if self.b.is_interior(w, x, y, z, cbb) && r.next_float() < prob && self.has_sturdy_neighbours(w, cbb, x, y, z, 2) {
            self.put(w, bs!("cobweb"), x, y, z, cbb);
        }
    }

    fn has_sturdy_neighbours(&self, w: &Region, cbb: &BoundingBox, x: i32, y: i32, z: i32, count: i32) -> bool {
        let p = self.b.world_pos(x, y, z);
        let mut n = 0;
        for d in Dir::ALL {
            let q = p.rel(d);
            if cbb.is_inside(q) && facts().sturdy(w.get(q), d.opposite()) {
                n += 1;
                if n >= count {
                    return true;
                }
            }
        }
        false
    }

    fn double_support(&self, w: &mut Region, cbb: &BoundingBox, x: i32, y: i32, z: i32) {
        let wood = self.ty.wood();
        let planks = block_of(self.ty.planks());
        if block_of(self.b.get(w, x, y, z, cbb)) == planks {
            self.pillar_down_or_chain_up(w, wood, x, y, z, cbb);
        }
        if block_of(self.b.get(w, x + 2, y, z, cbb)) == planks {
            self.pillar_down_or_chain_up(w, wood, x + 2, y, z, cbb);
        }
    }

    /// `fillPillarDownOrChainUp`.
    fn pillar_down_or_chain_up(&self, w: &mut Region, pillar: u16, x: i32, y: i32, z: i32, cbb: &BoundingBox) {
        let p = self.b.world_pos(x, y, z);
        if !cbb.is_inside(p) {
            return;
        }
        let wy = p.y;
        let mut dist = 1;
        let mut below = true;
        let mut above = true;
        while below || above {
            if below {
                let q = p.at_y(wy - dist);
                let s = w.get(q);
                let empty = super::piece::replaceable_by_structures(s) && block_name(s) != "lava";
                if !empty && facts().sturdy(s, Dir::Up) {
                    for py in wy - dist + 1..wy {
                        w.set2(p.at_y(py), pillar);
                    }
                    return;
                }
                below = dist <= 20 && empty && q.y > w.min_y + 1;
            }
            if above {
                let q = p.at_y(wy + dist);
                let s = w.get(q);
                let empty = super::piece::replaceable_by_structures(s);
                if !empty && facts().sturdy_center(s, Dir::Down) && !falling_block(s) {
                    w.set2(p.at_y(wy + 1), self.ty.fence());
                    for py in wy + 2..wy + dist {
                        w.set2(p.at_y(py), bs!("iron_chain"));
                    }
                    return;
                }
                above = dist <= 50 && empty && q.y < w.max_y();
            }
            dist += 1;
        }
    }
}

/// `instanceof FallingBlock`.
fn falling_block(s: u16) -> bool {
    let n = block_name(s);
    matches!(n, "sand" | "red_sand" | "gravel" | "dragon_egg") || n.ends_with("anvil") || n.ends_with("_concrete_powder")
}

impl Piece for MPiece {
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
        t.insert("MST", Tag::Int(self.ty as i32));
        match &self.kind {
            Kind::Corridor { has_rails, spider, placed_spider, sections } => {
                t.insert("hr", Tag::Byte(*has_rails as i8));
                t.insert("sc", Tag::Byte(*spider as i8));
                t.insert("hps", Tag::Byte(*placed_spider as i8));
                t.insert("Num", Tag::Int(*sections));
            }
            Kind::Crossing { direction, two_floored } => {
                t.insert("tf", Tag::Byte(*two_floored as i8));
                t.insert("D", Tag::Byte(direction.map(|d| d.data_2d()).unwrap_or(0) as i8));
            }
            Kind::Room { entrances } => {
                t.insert("Entrances", Tag::List(11, entrances.iter().map(|e| Tag::IntArray(e.to_ints())).collect()));
            }
            Kind::Stairs => {}
        }
    }

    fn place(&mut self, w: &mut Region, _g: &Generator, r: &mut Random, cbb: &BoundingBox, _ref_pos: P) {
        if self.invalid_location(w, cbb) {
            return;
        }
        let air = cave_air();
        let bb = self.b.bb;
        match self.kind.clone() {
            Kind::Corridor { has_rails, spider, sections, .. } => {
                let length = sections * 5 - 1;
                let planks = self.ty.planks();
                self.fill(w, cbb, 0, 0, 0, 2, 1, length, air, air);
                self.maybe_fill(w, cbb, r, 0.8, 0, 2, 0, 2, 2, length, air, air, false);
                if spider {
                    self.maybe_fill(w, cbb, r, 0.6, 0, 0, 0, 2, 1, length, bs!("cobweb"), air, true);
                }
                for section in 0..sections {
                    let z = 2 + section * 5;
                    self.place_support(w, cbb, 0, 0, z, 2, 2, r);
                    self.maybe_cobweb(w, cbb, r, 0.1, 0, 2, z - 1);
                    self.maybe_cobweb(w, cbb, r, 0.1, 2, 2, z - 1);
                    self.maybe_cobweb(w, cbb, r, 0.1, 0, 2, z + 1);
                    self.maybe_cobweb(w, cbb, r, 0.1, 2, 2, z + 1);
                    self.maybe_cobweb(w, cbb, r, 0.05, 0, 2, z - 2);
                    self.maybe_cobweb(w, cbb, r, 0.05, 2, 2, z - 2);
                    self.maybe_cobweb(w, cbb, r, 0.05, 0, 2, z + 2);
                    self.maybe_cobweb(w, cbb, r, 0.05, 2, 2, z + 2);
                    if r.next_int_bound(100) == 0 {
                        self.minecart_chest(w, cbb, r, 2, 0, z - 1);
                    }
                    if r.next_int_bound(100) == 0 {
                        self.minecart_chest(w, cbb, r, 0, 0, z + 1);
                    }
                    let placed = matches!(self.kind, Kind::Corridor { placed_spider: true, .. });
                    if spider && !placed {
                        let nz = z - 1 + r.next_int_bound(3);
                        let p = self.b.world_pos(1, 0, nz);
                        if cbb.is_inside(p) && self.b.is_interior(w, 1, 0, nz, cbb) {
                            if let Kind::Corridor { placed_spider, .. } = &mut self.kind {
                                *placed_spider = true;
                            }
                            w.set2(p, bs!("spawner"));
                            if w.has_block_entity_at(p) {
                                w.set_block_entity(p, crate::world::worldgen::feature::misc::spawner_nbt("minecraft:cave_spider"));
                            }
                        }
                    }
                }
                for x in 0..=2 {
                    for z in 0..=length {
                        self.set_planks(w, cbb, planks, x, -1, z);
                    }
                }
                self.double_support(w, cbb, 0, -1, 2);
                if sections > 1 {
                    self.double_support(w, cbb, 0, -1, length - 2);
                }
                if has_rails {
                    let rail = bs!("rail[shape=north_south]");
                    for z in 0..=length {
                        let floor = self.b.get(w, 1, -1, z, cbb);
                        if !is_air(floor) && solid_render(floor) {
                            let prob = if self.b.is_interior(w, 1, 0, z, cbb) { 0.7 } else { 0.9 };
                            self.maybe_put(w, cbb, r, prob, 1, 0, z, rail);
                        }
                    }
                }
            }
            Kind::Crossing { two_floored, .. } => {
                let planks = self.ty.planks();
                if two_floored {
                    self.fill(w, cbb, bb.min_x + 1, bb.min_y, bb.min_z, bb.max_x - 1, bb.min_y + 3 - 1, bb.max_z, air, air);
                    self.fill(w, cbb, bb.min_x, bb.min_y, bb.min_z + 1, bb.max_x, bb.min_y + 3 - 1, bb.max_z - 1, air, air);
                    self.fill(w, cbb, bb.min_x + 1, bb.max_y - 2, bb.min_z, bb.max_x - 1, bb.max_y, bb.max_z, air, air);
                    self.fill(w, cbb, bb.min_x, bb.max_y - 2, bb.min_z + 1, bb.max_x, bb.max_y, bb.max_z - 1, air, air);
                    self.fill(w, cbb, bb.min_x + 1, bb.min_y + 3, bb.min_z + 1, bb.max_x - 1, bb.min_y + 3, bb.max_z - 1, air, air);
                } else {
                    self.fill(w, cbb, bb.min_x + 1, bb.min_y, bb.min_z, bb.max_x - 1, bb.max_y, bb.max_z, air, air);
                    self.fill(w, cbb, bb.min_x, bb.min_y, bb.min_z + 1, bb.max_x, bb.max_y, bb.max_z - 1, air, air);
                }
                for (x, z) in [(bb.min_x + 1, bb.min_z + 1), (bb.min_x + 1, bb.max_z - 1), (bb.max_x - 1, bb.min_z + 1), (bb.max_x - 1, bb.max_z - 1)] {
                    if !is_air(self.b.get(w, x, bb.max_y + 1, z, cbb)) {
                        self.fill(w, cbb, x, bb.min_y, z, x, bb.max_y, z, planks, air);
                    }
                }
                let y = bb.min_y - 1;
                for x in bb.min_x..=bb.max_x {
                    for z in bb.min_z..=bb.max_z {
                        self.set_planks(w, cbb, planks, x, y, z);
                    }
                }
            }
            Kind::Room { entrances } => {
                self.fill(w, cbb, bb.min_x, bb.min_y + 1, bb.min_z, bb.max_x, (bb.min_y + 3).min(bb.max_y), bb.max_z, air, air);
                for e in &entrances {
                    self.fill(w, cbb, e.min_x, e.max_y - 2, e.min_z, e.max_x, e.max_y, e.max_z, air, air);
                }
                // generateUpperHalfSphere through the shaft's own placeBlock
                let (x0, y0, z0, x1, y1, z1) = (bb.min_x, bb.min_y + 4, bb.min_z, bb.max_x, bb.max_y, bb.max_z);
                let dx = (x1 - x0 + 1) as f32;
                let dy = (y1 - y0 + 1) as f32;
                let dz = (z1 - z0 + 1) as f32;
                let cx = x0 as f32 + dx / 2.0;
                let cz = z0 as f32 + dz / 2.0;
                for y in y0..=y1 {
                    let ny = (y - y0) as f32 / dy;
                    for x in x0..=x1 {
                        let nx = (x as f32 - cx) / (dx * 0.5);
                        for z in z0..=z1 {
                            let nz = (z as f32 - cz) / (dz * 0.5);
                            if nx * nx + ny * ny + nz * nz <= 1.05 {
                                self.put(w, air, x, y, z, cbb);
                            }
                        }
                    }
                }
            }
            Kind::Stairs => {
                self.fill(w, cbb, 0, 5, 0, 2, 7, 1, air, air);
                self.fill(w, cbb, 0, 0, 7, 2, 2, 8, air, air);
                for i in 0..5 {
                    self.fill(w, cbb, 0, 5 - i - if i < 4 { 1 } else { 0 }, 2 + i, 2, 7 - i, 2 + i, air, air);
                }
            }
        }
    }
}

impl MPiece {
    /// `MineShaftCorridor.createChest`: a rail with a chest minecart on it.
    fn minecart_chest(&self, w: &mut Region, cbb: &BoundingBox, r: &mut Random, x: i32, y: i32, z: i32) -> bool {
        let p = self.b.world_pos(x, y, z);
        if cbb.is_inside(p) && is_air(w.get(p)) && !is_air(w.get(p.below())) {
            let rail = if r.next_bool() { bs!("rail[shape=north_south]") } else { bs!("rail[shape=east_west]") };
            self.put(w, rail, x, y, z, cbb);
            let mut c = Compound::new();
            c.insert("id", Tag::String("minecraft:chest_minecart".into()));
            c.insert("Pos", Tag::List(6, vec![Tag::Double(p.x as f64 + 0.5), Tag::Double(p.y as f64 + 0.5), Tag::Double(p.z as f64 + 0.5)]));
            c.insert("LootTable", Tag::String("minecraft:chests/abandoned_mineshaft".into()));
            c.insert("HasTicked", Tag::Byte(1)); // (which says that it has not)
            c.insert("LootTableSeed", Tag::Long(r.next_long()));
            w.add_entity(c);
            return true;
        }
        false
    }
}

/// The piece as it was saved.
pub fn read(id: &str, c: &Compound) -> Option<Box<dyn Piece>> {
    let (name, kind) = match id {
        "mscorridor" => {
            let kind = Kind::Corridor { has_rails: c.flag("hr"), spider: c.flag("sc"), placed_spider: c.flag("hps"), sections: c.int("Num").unwrap_or(0) as i32 };
            ("mscorridor", kind)
        }
        "mscrossing" => ("mscrossing", Kind::Crossing { direction: Some(Dir::from_2d(c.int("D").unwrap_or(0) as i32)), two_floored: c.flag("tf") }),
        "msroom" => {
            let boxes = c.list("Entrances").unwrap_or(&[]);
            let entrances = boxes.iter().filter_map(|t| if let Tag::IntArray(v) = t { BoundingBox::from_ints(v) } else { None }).collect();
            ("msroom", Kind::Room { entrances })
        }
        "msstairs" => ("msstairs", Kind::Stairs),
        _ => return None,
    };
    let ty = if c.int("MST") == Some(1) { Ty::Mesa } else { Ty::Normal };
    Some(Box::new(MPiece { b: PieceBase::read(name, c)?, ty, kind }))
}
