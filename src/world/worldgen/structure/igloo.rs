//! Igloos (`IglooStructure`, `IglooPieces`).

use super::bb::BoundingBox;
use super::piece::{PieceBase, Rotation};
use super::template::{Processor, Settings, TemplatePiece, relative_position};
use super::{Gc, Piece};
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::feature::level::*;
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::terrain::Generator;
use std::sync::Arc;

const TOP: &str = "minecraft:igloo/top";
const MIDDLE: &str = "minecraft:igloo/middle";
const BOTTOM: &str = "minecraft:igloo/bottom";

fn pivot(loc: &str) -> P {
    match loc {
        TOP => P::new(3, 5, 5),
        MIDDLE => P::new(1, 3, 1),
        _ => P::new(3, 6, 7),
    }
}

fn offset(loc: &str) -> P {
    match loc {
        TOP => P::new(0, 0, 0),
        MIDDLE => P::new(2, -3, 4),
        _ => P::new(0, -3, -2),
    }
}

fn settings(r: Rotation, loc: &str) -> Settings {
    Settings { rotation: r, pivot: pivot(loc), processors: vec![Arc::new(Processor::ignore(&["structure_block"]))], waterlogging: false, ..Default::default() }
}

pub struct Igloo {
    t: TemplatePiece,
}

impl Igloo {
    fn new(loc: &str, pos: P, r: Rotation, depth: i32) -> Self {
        let o = offset(loc);
        let p = pos.offset(o.x, o.y, o.z).below_n(depth);
        Igloo { t: TemplatePiece::new("iglu", 0, loc, loc.to_string(), settings(r, loc), p) }
    }
}

/// `IglooStructure.findGenerationPoint` + `IglooPieces.addPieces`.
pub fn generate(gc: &mut Gc) -> Option<Vec<Box<dyn Piece>>> {
    gc.on_top_of_chunk_center(Hm::WorldSurfaceWg).filter(|p| gc.is_valid_biome(*p))?;
    let start = P::new(gc.cx * 16, 90, gc.cz * 16);
    let r = Rotation::random(&mut gc.random);
    let mut pieces: Vec<Box<dyn Piece>> = Vec::new();
    if gc.random.next_double() < 0.5 {
        let depth = gc.random.next_int_bound(8) + 4;
        pieces.push(Box::new(Igloo::new(BOTTOM, start, r, depth * 3)));
        for i in 0..depth - 1 {
            pieces.push(Box::new(Igloo::new(MIDDLE, start, r, i * 3)));
        }
    }
    pieces.push(Box::new(Igloo::new(TOP, start, r, 0)));
    Some(pieces)
}

impl Piece for Igloo {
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
    }

    fn place(&mut self, w: &mut Region, _g: &Generator, r: &mut Random, cbb: &BoundingBox, ref_pos: P) {
        let loc = self.t.name.clone();
        let s = settings(self.t.settings.rotation, &loc);
        let o = offset(&loc);
        let entrance = self.t.pos.add(relative_position(&s, P::new(3 - o.x, 0, -o.z)));
        let height = w.height_at(Hm::WorldSurfaceWg, entrance.x, entrance.z);
        let old = self.t.pos;
        self.t.pos = self.t.pos.offset(0, height - 90 - 1, 0);
        self.t.place(w, r, cbb, ref_pos, |id, p, w, r, _cbb| {
            if id == "chest" {
                w.set(p, blocks().s_air, 3);
                let below = p.below();
                if w.has_block_entity_at(below) && block_name(w.get(below)) == "chest" {
                    super::piece::set_loot(w, below, "minecraft:chest", "minecraft:chests/igloo_chest", r.next_long());
                }
            }
        });
        if loc == TOP {
            let trap = self.t.pos.add(relative_position(&s, P::new(3, 0, 5)));
            let below = w.get(trap.below());
            if !is_air(below) && block_name(below) != "ladder" {
                w.set(trap, default_state("snow_block"), 3);
            }
        }
        self.t.pos = old;
    }
}

/// The piece as it was saved.
pub fn read(_id: &str, c: &Compound) -> Option<Box<dyn Piece>> {
    let (name, pos) = TemplatePiece::read(c)?;
    let s = settings(Rotation::from_name(c.str("Rot")?)?, name);
    Some(Box::new(Igloo { t: TemplatePiece::new("iglu", 0, name, name.to_string(), s, pos) }))
}
