//! Nether fossils (`NetherFossilStructure`, `NetherFossilPieces`).

use super::bb::BoundingBox;
use super::piece::{PieceBase, Rotation, rotate_state};
use super::template::{Processor, Settings, TemplatePiece};
use super::{Gc, Piece};
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::aquifer::{AIR, SOLID};
use crate::world::worldgen::feature::level::*;
use crate::world::worldgen::providers::HeightP;
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::terrain::Generator;
use std::sync::Arc;

fn settings(r: Rotation) -> Settings {
    Settings { rotation: r, processors: vec![Arc::new(Processor::ignore(&["structure_block", "air"]))], ..Default::default() }
}

pub struct NetherFossil {
    t: TemplatePiece,
}

/// `NetherFossilStructure.findGenerationPoint` + `NetherFossilPieces.addPieces`.
pub fn generate(gc: &mut Gc) -> Option<Vec<Box<dyn Piece>>> {
    let x = gc.cx * 16 + gc.random.next_int_bound(16);
    let z = gc.cz * 16 + gc.random.next_int_bound(16);
    let sea_level = gc.g.settings.sea_level;
    let height = HeightP::parse(gc.def.json.get("height")?).ok()?;
    let anchors = gc.anchors();
    let mut y = height.sample(&mut gc.random, &anchors);
    let (col_min, col) = gc.g.base_column(x, z);
    // NoiseColumn.getBlock: AIR outside the stored range
    let at = |y: i32| col.get((y - col_min) as usize).copied().filter(|_| y >= col_min).unwrap_or(AIR);
    while y > sea_level {
        y -= 1;
        if at(y + 1) == AIR && at(y) == SOLID {
            break;
        }
    }
    if y <= sea_level {
        return None;
    }
    let pos = P::new(x, y, z);
    if !gc.is_valid_biome(pos) {
        return None;
    }
    let r = Rotation::random(&mut gc.random);
    let loc = format!("minecraft:nether_fossils/fossil_{}", gc.random.next_int_bound(14) + 1);
    Some(vec![Box::new(NetherFossil { t: TemplatePiece::new("nefos", 0, &loc, loc.clone(), settings(r), pos) })])
}

impl Piece for NetherFossil {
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
        // vanilla widens the chunk box to the whole fossil
        let fossil = self.t.template.bounding_box_for(&self.t.settings, self.t.pos);
        let mut cbb = *cbb;
        cbb.encapsulate(&fossil);
        self.t.place(w, r, &cbb, ref_pos, |_, _, _, _, _| {});
        // placeDriedGhast
        let c = fossil.center();
        let mut pr = Random::legacy(w.seed).fork_positional().at(c.x, c.y, c.z);
        if pr.next_float() < 0.5 {
            let x = fossil.min_x + pr.next_int_bound(fossil.x_span());
            let z = fossil.min_z + pr.next_int_bound(fossil.z_span());
            let p = P::new(x, fossil.min_y, z);
            if w.is_air(p) && cbb.is_inside(p) {
                w.set(p, rotate_state(default_state("dried_ghast"), Rotation::random(&mut pr)), 2);
            }
        }
    }
}

/// The piece as it was saved.
pub fn read(_id: &str, c: &Compound) -> Option<Box<dyn Piece>> {
    let (name, pos) = TemplatePiece::read(c)?;
    let s = settings(Rotation::from_name(c.str("Rot")?)?);
    Some(Box::new(NetherFossil { t: TemplatePiece::new("nefos", 0, name, name.to_string(), s, pos) }))
}
