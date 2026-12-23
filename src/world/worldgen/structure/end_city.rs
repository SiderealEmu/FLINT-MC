//! End cities (`EndCityStructure`, `EndCityPieces`).

use super::bb::BoundingBox;
use super::piece::{Mirror, PieceBase, Rotation};
use super::template::{self, Processor, Settings, TemplatePiece};
use super::{Gc, Piece};
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::feature::level::*;
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::terrain::Generator;
use std::sync::Arc;

const ZERO: P = P::new(0, 0, 0);

fn settings(overwrite: bool, r: Rotation) -> Settings {
    let ignore: &[&str] = if overwrite { &["structure_block"] } else { &["structure_block", "air"] };
    Settings { rotation: r, ignore_entities: true, processors: vec![Arc::new(Processor::ignore(ignore))], ..Default::default() }
}

fn location(name: &str) -> String {
    format!("minecraft:end_city/{name}")
}

/// A piece while the city is laid out: what `EndCityPiece` holds that the layout reads.
#[derive(Clone)]
struct Node {
    name: &'static str,
    pos: P,
    rot: Rotation,
    overwrite: bool,
    depth: i32,
    bb: BoundingBox,
}

fn node(name: &'static str, pos: P, rot: Rotation, overwrite: bool) -> Node {
    let bb = template::get(&location(name)).bounding_box(pos, rot, ZERO, Mirror::None);
    Node { name, pos, rot, overwrite, depth: 0, bb }
}

/// `addPiece`: the child placed where `offset` (in the parent's frame) lands.
fn add(parent: &Node, offset: P, name: &'static str, rot: Rotation, overwrite: bool) -> Node {
    let o = template::transform(offset, Mirror::None, parent.rot, ZERO);
    node(name, parent.pos.add(o), rot, overwrite)
}

fn push(pieces: &mut Vec<Node>, n: Node) -> Node {
    pieces.push(n.clone());
    n
}

#[derive(Clone, Copy)]
enum Section {
    HouseTower,
    Tower,
    TowerBridge,
    FatTower,
}

const TOWER_BRIDGES: [(Rotation, P); 4] =
    [(Rotation::None, P::new(1, -1, 0)), (Rotation::Cw90, P::new(6, -1, 1)), (Rotation::Ccw90, P::new(0, -1, 5)), (Rotation::Cw180, P::new(5, -1, 6))];
const FAT_TOWER_BRIDGES: [(Rotation, P); 4] =
    [(Rotation::None, P::new(4, -1, 0)), (Rotation::Cw90, P::new(12, -1, 4)), (Rotation::Ccw90, P::new(0, -1, 8)), (Rotation::Cw180, P::new(8, -1, 12))];

struct Layout<'r> {
    r: &'r mut Random,
    /// `TOWER_BRIDGE_GENERATOR.shipCreated`: once per city, even if that branch is dropped.
    ship_created: bool,
}

impl Layout<'_> {
    /// `recursiveChildren`.
    fn children(&mut self, s: Section, depth: i32, parent: &Node, offset: P, pieces: &mut Vec<Node>) -> bool {
        if depth > 8 {
            return false;
        }
        let mut child = Vec::new();
        if self.generate(s, depth, parent, offset, &mut child) {
            let tag = self.r.next_int();
            let mut collision = false;
            for c in child.iter_mut() {
                c.depth = tag;
                if let Some(hit) = pieces.iter().find(|p| p.bb.intersects(&c.bb)) {
                    if hit.depth != parent.depth {
                        collision = true;
                        break;
                    }
                }
            }
            if !collision {
                pieces.extend(child);
                return true;
            }
        }
        false
    }

    fn generate(&mut self, s: Section, depth: i32, parent: &Node, offset: P, pieces: &mut Vec<Node>) -> bool {
        let rot = parent.rot;
        match s {
            Section::HouseTower => {
                if depth > 8 {
                    return false;
                }
                let mut last = push(pieces, add(parent, offset, "base_floor", rot, true));
                match self.r.next_int_bound(3) {
                    0 => {
                        push(pieces, add(&last, P::new(-1, 4, -1), "base_roof", rot, true));
                    }
                    1 => {
                        last = push(pieces, add(&last, P::new(-1, 0, -1), "second_floor_2", rot, false));
                        last = push(pieces, add(&last, P::new(-1, 8, -1), "second_roof", rot, false));
                        self.children(Section::Tower, depth + 1, &last, ZERO, pieces);
                    }
                    _ => {
                        last = push(pieces, add(&last, P::new(-1, 0, -1), "second_floor_2", rot, false));
                        last = push(pieces, add(&last, P::new(-1, 4, -1), "third_floor_2", rot, false));
                        last = push(pieces, add(&last, P::new(-1, 8, -1), "third_roof", rot, true));
                        self.children(Section::Tower, depth + 1, &last, ZERO, pieces);
                    }
                }
                true
            }
            Section::Tower => {
                let (dx, dz) = (3 + self.r.next_int_bound(2), 3 + self.r.next_int_bound(2));
                let mut last = push(pieces, add(parent, P::new(dx, -3, dz), "tower_base", rot, true));
                last = push(pieces, add(&last, P::new(0, 7, 0), "tower_piece", rot, true));
                let mut bridge = (self.r.next_int_bound(3) == 0).then(|| last.clone());
                let height = 1 + self.r.next_int_bound(3);
                for i in 0..height {
                    last = push(pieces, add(&last, P::new(0, 4, 0), "tower_piece", rot, true));
                    if i < height - 1 && self.r.next_bool() {
                        bridge = Some(last.clone());
                    }
                }
                if let Some(b) = bridge {
                    for (brot, boff) in TOWER_BRIDGES {
                        if self.r.next_bool() {
                            let start = push(pieces, add(&b, boff, "bridge_end", rot.then(brot), true));
                            self.children(Section::TowerBridge, depth + 1, &start, ZERO, pieces);
                        }
                    }
                } else if depth != 7 {
                    return self.children(Section::FatTower, depth + 1, &last, ZERO, pieces);
                }
                push(pieces, add(&last, P::new(-1, 4, -1), "tower_top", rot, true));
                true
            }
            Section::TowerBridge => {
                let len = self.r.next_int_bound(4) + 1;
                let mut first = add(parent, P::new(0, 0, -4), "bridge_piece", rot, true);
                first.depth = -1;
                let mut last = push(pieces, first);
                let mut next_y = 0;
                for _ in 0..len {
                    if self.r.next_bool() {
                        last = push(pieces, add(&last, P::new(0, next_y, -4), "bridge_piece", rot, true));
                        next_y = 0;
                    } else {
                        last = if self.r.next_bool() {
                            push(pieces, add(&last, P::new(0, next_y, -4), "bridge_steep_stairs", rot, true))
                        } else {
                            push(pieces, add(&last, P::new(0, next_y, -8), "bridge_gentle_stairs", rot, true))
                        };
                        next_y = 4;
                    }
                }
                if !self.ship_created && self.r.next_int_bound(10 - depth) == 0 {
                    let (sx, sz) = (-8 + self.r.next_int_bound(8), -70 + self.r.next_int_bound(10));
                    push(pieces, add(&last, P::new(sx, next_y, sz), "ship", rot, true));
                    self.ship_created = true;
                } else if !self.children(Section::HouseTower, depth + 1, &last, P::new(-3, next_y + 1, -11), pieces) {
                    return false;
                }
                let mut end = add(&last, P::new(4, next_y, 0), "bridge_end", rot.then(Rotation::Cw180), true);
                end.depth = -1;
                pieces.push(end);
                true
            }
            Section::FatTower => {
                let mut last = push(pieces, add(parent, P::new(-3, 4, -3), "fat_tower_base", rot, true));
                last = push(pieces, add(&last, P::new(0, 4, 0), "fat_tower_middle", rot, true));
                let mut i = 0;
                while i < 2 && self.r.next_int_bound(3) != 0 {
                    last = push(pieces, add(&last, P::new(0, 8, 0), "fat_tower_middle", rot, true));
                    for (brot, boff) in FAT_TOWER_BRIDGES {
                        if self.r.next_bool() {
                            let start = push(pieces, add(&last, boff, "bridge_end", rot.then(brot), true));
                            self.children(Section::TowerBridge, depth + 1, &start, ZERO, pieces);
                        }
                    }
                    i += 1;
                }
                push(pieces, add(&last, P::new(-2, 8, -2), "fat_tower_top", rot, true));
                true
            }
        }
    }
}

/// `EndCityStructure.findGenerationPoint` + `EndCityPieces.startHouseTower`.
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
    let mut pieces = Vec::new();
    let mut last = push(&mut pieces, node("base_floor", start, rot, true));
    last = push(&mut pieces, add(&last, P::new(-1, 0, -1), "second_floor_1", rot, false));
    last = push(&mut pieces, add(&last, P::new(-1, 4, -1), "third_floor_1", rot, false));
    last = push(&mut pieces, add(&last, P::new(-1, 8, -1), "third_roof", rot, true));
    let mut layout = Layout { r: &mut gc.random, ship_created: false };
    layout.children(Section::Tower, 1, &last, ZERO, &mut pieces);
    Some(
        pieces
            .into_iter()
            .map(|n| {
                let loc = location(n.name);
                let mut t = TemplatePiece::new("ecp", 0, &loc, n.name.to_string(), settings(n.overwrite, n.rot), n.pos);
                t.b.gen_depth = n.depth;
                Box::new(EndCityPiece { t, overwrite: n.overwrite }) as Box<dyn Piece>
            })
            .collect(),
    )
}

pub struct EndCityPiece {
    t: TemplatePiece,
    overwrite: bool,
}

/// A shulker sentry (`EntityTypes.SHULKER.create(level, STRUCTURE)`, no finalizeSpawn).
fn shulker(p: P) -> Compound {
    let mut c = Compound::new();
    c.insert("id", Tag::String("minecraft:shulker".into()));
    c.insert("Pos", Tag::List(6, vec![Tag::Double(p.x as f64 + 0.5), Tag::Double(p.y as f64), Tag::Double(p.z as f64 + 0.5)]));
    c.insert("Rotation", Tag::List(5, vec![Tag::Float(0.0), Tag::Float(0.0)]));
    c
}

/// The elytra item frame on the end ship's wall (`new ItemFrame(level, pos, facing)`).
fn elytra_frame(p: P, facing: Dir) -> Compound {
    let (dx, _, dz) = facing.step();
    let (data3d, data2d) = match facing {
        Dir::North => (2, 2),
        Dir::South => (3, 0),
        Dir::West => (4, 1),
        _ => (5, 3),
    };
    let mut c = Compound::new();
    c.insert("id", Tag::String("minecraft:item_frame".into()));
    let pos = [p.x as f64 + 0.5 - 0.46875 * dx as f64, p.y as f64 + 0.5, p.z as f64 + 0.5 - 0.46875 * dz as f64];
    c.insert("Pos", Tag::List(6, pos.iter().map(|&v| Tag::Double(v)).collect()));
    c.insert("Rotation", Tag::List(5, vec![Tag::Float((data2d * 90) as f32), Tag::Float(0.0)]));
    c.insert("block_pos", Tag::IntArray(vec![p.x, p.y, p.z]));
    c.insert("Facing", Tag::Byte(data3d));
    let mut item = Compound::new();
    item.insert("id", Tag::String("minecraft:elytra".into()));
    item.insert("count", Tag::Int(1));
    c.insert("Item", Tag::Compound(item));
    c.insert("ItemRotation", Tag::Byte(0));
    c.insert("ItemDropChance", Tag::Float(1.0));
    c.insert("Invisible", Tag::Byte(0));
    c.insert("Fixed", Tag::Byte(0));
    c
}

impl Piece for EndCityPiece {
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
        t.insert("OW", Tag::Byte(self.overwrite as i8));
    }

    fn place(&mut self, w: &mut Region, _g: &Generator, r: &mut Random, cbb: &BoundingBox, ref_pos: P) {
        let rot = self.t.settings.rotation;
        self.t.place(w, r, cbb, ref_pos, |id, p, w, r, cbb| {
            if id.starts_with("Chest") {
                let chest = p.below();
                if cbb.is_inside(chest) {
                    super::shipwreck::set_container_loot(w, r, chest, "minecraft:chests/end_city_treasure");
                }
            } else if cbb.is_inside(p) {
                if id.starts_with("Sentry") {
                    w.add_entity(shulker(p));
                } else if id.starts_with("Elytra") {
                    w.add_entity(elytra_frame(p, rot.rotate(Dir::South)));
                }
            }
        });
    }
}

/// The piece as it was saved.
pub fn read(_id: &str, c: &Compound) -> Option<Box<dyn Piece>> {
    let (name, pos) = TemplatePiece::read(c)?;
    let overwrite = c.flag("OW");
    let t = TemplatePiece::new("ecp", 0, &location(name), name.to_string(), settings(overwrite, Rotation::from_name(c.str("Rot")?)?), pos);
    Some(Box::new(EndCityPiece { t, overwrite }))
}
