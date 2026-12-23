//! Shipwrecks (`ShipwreckStructure`, `ShipwreckPieces`).

use super::bb::BoundingBox;
use super::piece::{PieceBase, Rotation};
use super::template::{Processor, Settings, TemplatePiece};
use super::{Gc, Piece};
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::feature::level::*;
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::terrain::Generator;
use std::sync::Arc;

const BEACHED: [&str; 11] = [
    "with_mast",
    "sideways_full",
    "sideways_fronthalf",
    "sideways_backhalf",
    "rightsideup_full",
    "rightsideup_fronthalf",
    "rightsideup_backhalf",
    "with_mast_degraded",
    "rightsideup_full_degraded",
    "rightsideup_fronthalf_degraded",
    "rightsideup_backhalf_degraded",
];

const OCEAN: [&str; 20] = [
    "with_mast",
    "upsidedown_full",
    "upsidedown_fronthalf",
    "upsidedown_backhalf",
    "sideways_full",
    "sideways_fronthalf",
    "sideways_backhalf",
    "rightsideup_full",
    "rightsideup_fronthalf",
    "rightsideup_backhalf",
    "with_mast_degraded",
    "upsidedown_full_degraded",
    "upsidedown_fronthalf_degraded",
    "upsidedown_backhalf_degraded",
    "sideways_full_degraded",
    "sideways_fronthalf_degraded",
    "sideways_backhalf_degraded",
    "rightsideup_full_degraded",
    "rightsideup_fronthalf_degraded",
    "rightsideup_backhalf_degraded",
];

fn settings(r: Rotation) -> Settings {
    Settings { rotation: r, pivot: P::new(4, 0, 15), processors: vec![Arc::new(Processor::ignore(&["air", "structure_block"]))], ..Default::default() }
}

pub struct Shipwreck {
    t: TemplatePiece,
    beached: bool,
    height_adjusted: bool,
}

impl Shipwreck {
    fn too_big(&self) -> bool {
        self.t.template.size.x > 32 || self.t.template.size.y > 32
    }
    fn beached_position(&self, min_y: i32, r: &mut Random) -> i32 {
        min_y - self.t.template.size.y / 2 - r.next_int_bound(3)
    }
    fn adjust_height(&mut self, y: i32) {
        self.height_adjusted = true;
        self.t.pos = P::new(self.t.pos.x, y, self.t.pos.z);
    }
}

/// `ShipwreckStructure.findGenerationPoint` + `generatePieces`.
pub fn generate(gc: &mut Gc) -> Option<Vec<Box<dyn Piece>>> {
    let beached = gc.def.json.get("is_beached").and_then(|v| v.as_bool()).unwrap_or(false);
    let hm = if beached { Hm::WorldSurfaceWg } else { Hm::OceanFloorWg };
    gc.on_top_of_chunk_center(hm).filter(|p| gc.is_valid_biome(*p))?;
    let r = Rotation::random(&mut gc.random);
    let pos = P::new(gc.cx * 16, 90, gc.cz * 16);
    let list: &[&str] = if beached { &BEACHED } else { &OCEAN };
    let name = format!("minecraft:shipwreck/{}", list[gc.random.next_int_bound(list.len() as i32) as usize]);
    let mut piece = Shipwreck { t: TemplatePiece::new("shipwreck", 0, &name, name.clone(), settings(r), pos), beached, height_adjusted: false };
    if piece.too_big() {
        let bb = piece.t.b.bb;
        let y = if beached {
            let min_y = gc.lowest_y_at(bb.min_x, bb.min_z, bb.x_span(), bb.z_span());
            piece.beached_position(min_y, &mut gc.random)
        } else {
            gc.mean_first_occupied_height(bb.min_x, bb.x_span(), bb.min_z, bb.z_span())
        };
        piece.adjust_height(y);
    }
    Some(vec![Box::new(piece)])
}

impl Piece for Shipwreck {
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
        t.insert("isBeached", Tag::Byte(self.beached as i8));
        t.insert("height_adjusted", Tag::Byte(self.height_adjusted as i8));
    }

    fn place(&mut self, w: &mut Region, _g: &Generator, r: &mut Random, cbb: &BoundingBox, ref_pos: P) {
        if !self.height_adjusted && !self.too_big() {
            let size = self.t.template.size;
            let hm = if self.beached { Hm::WorldSurfaceWg } else { Hm::OceanFloorWg };
            let mut min_y = w.max_y() + 1;
            let mut mean = 0;
            let base = size.x * size.z;
            if base == 0 {
                mean = w.height_at(hm, self.t.pos.x, self.t.pos.z);
            } else {
                for z in self.t.pos.z..self.t.pos.z + size.z {
                    for x in self.t.pos.x..self.t.pos.x + size.x {
                        let h = w.height_at(hm, x, z);
                        mean += h;
                        min_y = min_y.min(h);
                    }
                }
                mean /= base;
            }
            let y = if self.beached { self.beached_position(min_y, r) } else { mean };
            self.adjust_height(y);
        }
        self.t.place(w, r, cbb, ref_pos, |id, p, w, r, _cbb| {
            let loot = match id {
                "map_chest" => "minecraft:chests/shipwreck_map",
                "treasure_chest" => "minecraft:chests/shipwreck_treasure",
                "supply_chest" => "minecraft:chests/shipwreck_supply",
                _ => return,
            };
            set_container_loot(w, r, p.below(), loot);
        });
    }
}

/// `RandomizableContainer.setBlockEntityLootTable`: only containers that take loot tables.
pub fn set_container_loot(w: &mut Region, r: &mut Random, p: P, loot: &str) {
    if !w.has_block_entity_at(p) {
        return;
    }
    let Some(ty) = crate::data::block_entities::of_block(block_name(w.get(p))) else { return };
    if matches!(ty, "chest" | "trapped_chest" | "barrel" | "dispenser" | "dropper" | "hopper" | "shulker_box" | "decorated_pot" | "crafter") {
        super::piece::set_loot(w, p, &format!("minecraft:{ty}"), loot, r.next_long());
    }
}

/// The piece as it was saved.
pub fn read(_id: &str, c: &Compound) -> Option<Box<dyn Piece>> {
    let (name, pos) = TemplatePiece::read(c)?;
    let t = TemplatePiece::new("shipwreck", 0, name, name.to_string(), settings(Rotation::from_name(c.str("Rot")?)?), pos);
    Some(Box::new(Shipwreck { t, beached: c.bool("isBeached"), height_adjusted: c.bool("height_adjusted") }))
}
