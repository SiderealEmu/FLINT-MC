//! Ocean ruins (`OceanRuinStructure`, `OceanRuinPieces`).

use super::bb::BoundingBox;
use super::piece::{Mirror, PieceBase, Rotation};
use super::template::{Processor, Settings, TemplatePiece, transform};
use super::{Gc, Piece};
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::feature::level::*;
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::terrain::Generator;
use serde_json::json;
use std::sync::{Arc, OnceLock};

const WARM: [&str; 8] = ["warm_1", "warm_2", "warm_3", "warm_4", "warm_5", "warm_6", "warm_7", "warm_8"];
const BIG_WARM: [&str; 4] = ["big_warm_4", "big_warm_5", "big_warm_6", "big_warm_7"];
const BRICK: [&str; 8] = ["brick_1", "brick_2", "brick_3", "brick_4", "brick_5", "brick_6", "brick_7", "brick_8"];
const CRACKED: [&str; 8] = ["cracked_1", "cracked_2", "cracked_3", "cracked_4", "cracked_5", "cracked_6", "cracked_7", "cracked_8"];
const MOSSY: [&str; 8] = ["mossy_1", "mossy_2", "mossy_3", "mossy_4", "mossy_5", "mossy_6", "mossy_7", "mossy_8"];
const BIG_BRICK: [&str; 4] = ["big_brick_1", "big_brick_2", "big_brick_3", "big_brick_8"];
const BIG_CRACKED: [&str; 4] = ["big_cracked_1", "big_cracked_2", "big_cracked_3", "big_cracked_8"];
const BIG_MOSSY: [&str; 4] = ["big_mossy_1", "big_mossy_2", "big_mossy_3", "big_mossy_8"];

/// `archyRuleProcessor`: up to 5 sand (gravel) blocks become suspicious ones with loot.
fn archy(cold: bool) -> Arc<Processor> {
    static P: OnceLock<[Arc<Processor>; 2]> = OnceLock::new();
    let make = |from: &str, to: &str, loot: &str| {
        let v = json!({"processor_type": "minecraft:capped", "limit": 5, "delegate": {"processor_type": "minecraft:rule", "rules": [{
            "input_predicate": {"predicate_type": "minecraft:block_match", "block": from},
            "location_predicate": {"predicate_type": "minecraft:always_true"},
            "output_state": {"Name": to},
            "block_entity_modifier": {"type": "minecraft:append_loot", "loot_table": loot}
        }]}});
        Arc::new(Processor::parse(&v).expect("archaeology processor"))
    };
    let p = P.get_or_init(|| {
        [
            make("minecraft:sand", "minecraft:suspicious_sand", "minecraft:archaeology/ocean_ruin_warm"),
            make("minecraft:gravel", "minecraft:suspicious_gravel", "minecraft:archaeology/ocean_ruin_cold"),
        ]
    });
    p[cold as usize].clone()
}

fn settings(r: Rotation, integrity: f32, cold: bool) -> Settings {
    let rot = Processor::parse(&json!({"processor_type": "minecraft:block_rot", "integrity": integrity})).expect("block_rot");
    Settings { rotation: r, processors: vec![Arc::new(rot), Arc::new(Processor::ignore(&["structure_block", "air"])), archy(cold)], ..Default::default() }
}

pub struct OceanRuin {
    t: TemplatePiece,
    integrity: f32,
    cold: bool,
    large: bool,
}

impl OceanRuin {
    fn new(name: &str, pos: P, r: Rotation, integrity: f32, cold: bool, large: bool) -> Self {
        let loc = format!("minecraft:underwater_ruin/{name}");
        OceanRuin { t: TemplatePiece::new("orp", 0, &loc, loc.clone(), settings(r, integrity, cold), pos), integrity, cold, large }
    }

    /// `getHeight`: sink the ruin when the sea floor under it drops away.
    fn height(&self, w: &Region, pos: P, corner: P) -> i32 {
        let mut new_y = pos.y;
        let mut min_y = 512;
        let top_y = new_y - 1;
        let mut area = 0;
        let ice = tag("ice");
        for z in pos.z.min(corner.z)..=pos.z.max(corner.z) {
            for x in pos.x.min(corner.x)..=pos.x.max(corner.x) {
                let mut floor_y = pos.y - 1;
                loop {
                    let p = P::new(x, floor_y, z);
                    let s = w.get(p);
                    if !((is_air(s) || w.fluid(p).is_water() || in_tag(s, ice)) && floor_y > w.min_y + 1) {
                        break;
                    }
                    floor_y -= 1;
                }
                min_y = min_y.min(floor_y);
                if floor_y < top_y - 2 {
                    area += 1;
                }
            }
        }
        let width = (pos.x - corner.x).abs();
        if top_y - min_y > 2 && area > width - 2 {
            new_y = min_y + 1;
        }
        new_y
    }
}

fn add_piece(out: &mut Vec<Box<dyn Piece>>, pos: P, rot: Rotation, r: &mut Random, cold: bool, large: bool, integrity: f32) {
    if !cold {
        let list: &[&str] = if large { &BIG_WARM } else { &WARM };
        let name = list[r.next_int_bound(list.len() as i32) as usize];
        out.push(Box::new(OceanRuin::new(name, pos, rot, integrity, cold, large)));
    } else {
        let (bricks, cracked, mossy): (&[&str], &[&str], &[&str]) = if large { (&BIG_BRICK, &BIG_CRACKED, &BIG_MOSSY) } else { (&BRICK, &CRACKED, &MOSSY) };
        let i = r.next_int_bound(bricks.len() as i32) as usize;
        out.push(Box::new(OceanRuin::new(bricks[i], pos, rot, integrity, cold, large)));
        out.push(Box::new(OceanRuin::new(cracked[i], pos, rot, 0.7, cold, large)));
        out.push(Box::new(OceanRuin::new(mossy[i], pos, rot, 0.5, cold, large)));
    }
}

/// `Mth.nextInt(random, min, max)`.
fn next_int(r: &mut Random, min: i32, max: i32) -> i32 {
    if min >= max { min } else { r.next_int_bound(max - min + 1) + min }
}

fn add_cluster(out: &mut Vec<Box<dyn Piece>>, r: &mut Random, rot: Rotation, p: P, cold: bool) {
    let parent = P::new(p.x, 90, p.z);
    let corner = transform(P::new(15, 0, 15), Mirror::None, rot, P::new(0, 0, 0)).add(parent);
    let parent_bb = BoundingBox::from_corners(parent, corner);
    let o = P::new(parent.x.min(corner.x), parent.y, parent.z.min(corner.z));
    let mut all = Vec::with_capacity(8);
    all.push(o.offset(-16 + next_int(r, 1, 8), 0, 16 + next_int(r, 1, 7)));
    all.push(o.offset(-16 + next_int(r, 1, 8), 0, next_int(r, 1, 7)));
    all.push(o.offset(-16 + next_int(r, 1, 8), 0, -16 + next_int(r, 4, 8)));
    all.push(o.offset(next_int(r, 1, 7), 0, 16 + next_int(r, 1, 7)));
    all.push(o.offset(next_int(r, 1, 7), 0, -16 + next_int(r, 4, 6)));
    all.push(o.offset(16 + next_int(r, 1, 7), 0, 16 + next_int(r, 3, 8)));
    all.push(o.offset(16 + next_int(r, 1, 7), 0, next_int(r, 1, 7)));
    all.push(o.offset(16 + next_int(r, 1, 7), 0, -16 + next_int(r, 4, 8)));
    let ruins = next_int(r, 4, 8);
    for _ in 0..ruins {
        if all.is_empty() {
            continue;
        }
        let pos = all.remove(r.next_int_bound(all.len() as i32) as usize);
        let next_rot = Rotation::random(r);
        let next_corner = transform(P::new(5, 0, 6), Mirror::None, next_rot, P::new(0, 0, 0)).add(pos);
        if !BoundingBox::from_corners(pos, next_corner).intersects(&parent_bb) {
            add_piece(out, pos, next_rot, r, cold, false, 0.8);
        }
    }
}

/// `OceanRuinStructure.findGenerationPoint` + `OceanRuinPieces.addPieces`.
pub fn generate(gc: &mut Gc) -> Option<Vec<Box<dyn Piece>>> {
    gc.on_top_of_chunk_center(Hm::OceanFloorWg).filter(|p| gc.is_valid_biome(*p))?;
    let j = &gc.def.json;
    let cold = j.get("biome_temp").and_then(|v| v.as_str()) == Some("cold");
    let large_p = j.get("large_probability").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let cluster_p = j.get("cluster_probability").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let pos = P::new(gc.cx * 16, 90, gc.cz * 16);
    let r = &mut gc.random;
    let rot = Rotation::random(r);
    let large = r.next_float() <= large_p;
    let mut out: Vec<Box<dyn Piece>> = Vec::new();
    add_piece(&mut out, pos, rot, r, cold, large, if large { 0.9 } else { 0.8 });
    if large && r.next_float() <= cluster_p {
        add_cluster(&mut out, r, rot, pos, cold);
    }
    Some(out)
}

impl Piece for OceanRuin {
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
        t.insert("Integrity", Tag::Float(self.integrity));
        t.insert("BiomeType", Tag::String(if self.cold { "COLD" } else { "WARM" }.into()));
        t.insert("IsLarge", Tag::Byte(self.large as i8));
    }

    fn place(&mut self, w: &mut Region, _g: &Generator, r: &mut Random, cbb: &BoundingBox, ref_pos: P) {
        // the piece keeps the position it settles at (vanilla moves templatePosition)
        let h = w.height_at(Hm::OceanFloorWg, self.t.pos.x, self.t.pos.z);
        self.t.pos = P::new(self.t.pos.x, h, self.t.pos.z);
        let size = self.t.template.size;
        let corner = transform(P::new(size.x - 1, 0, size.z - 1), Mirror::None, self.t.settings.rotation, P::new(0, 0, 0)).add(self.t.pos);
        let y = self.height(w, self.t.pos, corner);
        self.t.pos = P::new(self.t.pos.x, y, self.t.pos.z);
        let large = self.large;
        self.t.place(w, r, cbb, ref_pos, |id, p, w, r, _cbb| match id {
            "chest" => {
                let water = w.fluid(p).is_water();
                w.set(p, with_prop(default_state("chest"), "waterlogged", if water { "true" } else { "false" }), 2);
                let loot = if large { "minecraft:chests/underwater_ruin_big" } else { "minecraft:chests/underwater_ruin_small" };
                super::shipwreck::set_container_loot(w, r, p, loot);
            }
            "drowned" => {
                w.add_entity(super::scattered::structure_mob("minecraft:drowned", p));
                let s = if p.y > w.sea_level { blocks().s_air } else { blocks().s_water };
                w.set(p, s, 2);
            }
            _ => {}
        });
    }
}

/// The piece as it was saved.
pub fn read(_id: &str, c: &Compound) -> Option<Box<dyn Piece>> {
    let (name, pos) = TemplatePiece::read(c)?;
    let integrity = c.float("Integrity").unwrap_or(0.0) as f32;
    let cold = c.str("BiomeType") == Some("COLD");
    let s = settings(Rotation::from_name(c.str("Rot")?)?, integrity, cold);
    let t = TemplatePiece::new("orp", 0, name, name.to_string(), s, pos);
    Some(Box::new(OceanRuin { t, integrity, cold, large: c.bool("IsLarge") }))
}
