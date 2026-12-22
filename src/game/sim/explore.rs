//! Explorer and treasure maps: vanilla `ExplorationMapFunction` (chest loot such as
//! shipwreck treasure maps, and later cartographer trades). A new map is centred on the
//! nearest structure of the destination, drawn as a biome preview (water outlined in orange,
//! `MapItem.renderBiomePreviewMap`) and marked with the structure's decoration. Maps that
//! skip known structures claim the one they find (and the one the chest stands in), so two
//! maps don't lead to the same place.

use super::*;
use crate::game::loot::ExploreMap;
use crate::game::map::MapData;
use crate::world::worldgen::biome::{BiomeId, block_biome, zoom_seed};
use crate::world::worldgen::feature::predicate::biome_tag;
use crate::world::worldgen::sampler::Ctx;
use crate::world::worldgen::structure::{self, locate};
use std::collections::HashMap;

/// `MapColor.COLOR_ORANGE` and `COLOR_BROWN`; brightness LOW 0, NORMAL 1, HIGH 2, LOWEST 3.
const ORANGE: u8 = 15;
const BROWN: u8 = 26;
const LOW: u8 = 0;
const NORMAL: u8 = 1;
const HIGH: u8 = 2;
const LOWEST: u8 = 3;

/// The structures a destination names: a tag (nested tags expanded), one structure or a list
/// of them.
pub(super) fn structures_of(destination: &serde_json::Value) -> Vec<usize> {
    fn walk(tag: &str, out: &mut Vec<usize>, depth: u8) {
        let name = tag.strip_prefix("minecraft:").unwrap_or(tag);
        let Some(j) = items::datapack_json(&format!("tags/worldgen/structure/{name}")) else { return };
        for e in j.get("values").and_then(|v| v.as_array()).into_iter().flatten() {
            let n = e.as_str().or_else(|| e.get("id").and_then(|x| x.as_str())).unwrap_or("");
            match n.strip_prefix('#') {
                Some(inner) if depth < 8 => walk(inner, out, depth + 1),
                Some(_) => {}
                None => {
                    if let Some(d) = structure::registry().def(n.strip_prefix("minecraft:").unwrap_or(n)) {
                        if !out.contains(&d) {
                            out.push(d);
                        }
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    for name in destination.as_array().map_or(std::slice::from_ref(destination), |l| l).iter().filter_map(|d| d.as_str()) {
        match name.strip_prefix('#') {
            Some(tag) => walk(tag, &mut out, 0),
            None => out.extend(structure::registry().def(name.strip_prefix("minecraft:").unwrap_or(name))),
        }
    }
    out
}

impl Sim {
    /// `ExplorationMapFunction.run` past its checks: the new map's id and the structure's
    /// locate position, or None when no structure was found.
    pub(super) fn explore_map(&mut self, req: &ExploreMap) -> Option<(i32, [i32; 3])> {
        let world = self.world.clone();
        let g = world.structure_generator().filter(|_| world.generates_structures())?; // none without structures
        let wanted = structures_of(req.destination);
        if wanted.is_empty() {
            return None;
        }
        let origin = req.origin.map(|v| v.floor() as i32);
        if req.skip_known {
            claim_structure_at(&world, g, &wanted, origin);
        }
        let mut accept = |start: (i32, i32), st: usize| -> bool {
            if !req.skip_known {
                return true;
            }
            // `tryAddReference`: a structure already on a map is passed over.
            let pos = ChunkPos { x: start.0, z: start.1 };
            if world.start_references(pos, st).unwrap_or(0) >= 1 {
                return false;
            }
            world.add_start_reference(pos, st);
            true
        };
        let (at, _) = locate::find_nearest(g, &wanted, origin, req.radius, &mut accept)?;
        let mut data = MapData::fresh(at[0] as f64, at[2] as f64, req.zoom, true, true, world.dim().key());
        biome_preview(&world, g, &mut data);
        Some((self.maps.add(data), at))
    }
}

/// `claimStructureAt`: the structure of the destination the loot sits in (one of its pieces
/// holds the position) gets a map reference, so the map leads somewhere else.
fn claim_structure_at(world: &World, g: &crate::world::worldgen::terrain::Generator, wanted: &[usize], pos: [i32; 3]) {
    let Some(store) = world.structure_store() else { return };
    let p = crate::world::worldgen::feature::level::P { x: pos[0], y: pos[1], z: pos[2] };
    for (st, starts) in store.references(g, pos[0] >> 4, pos[2] >> 4) {
        if !wanted.contains(&st) {
            continue;
        }
        for s in starts {
            let (inside, cx, cz) = {
                let s = s.lock().unwrap();
                (s.pieces.iter().any(|piece| piece.bb().is_inside(p)), s.cx, s.cz)
            };
            if inside {
                let at = ChunkPos { x: cx, z: cz };
                if world.start_references(at, st).unwrap_or(0) < 1 {
                    world.add_start_reference(at, st);
                }
                return;
            }
        }
    }
}

/// `MapItem.renderBiomePreviewMap`: water biomes (#water_on_map_outlines) at sea level,
/// one sample per map pixel, drawn as orange shores with stripes over open water and brown
/// land along the coast. Everything else stays blank.
fn biome_preview(world: &World, g: &crate::world::worldgen::terrain::Generator, data: &mut MapData) {
    let mut water: Vec<BiomeId> = Vec::new();
    biome_tag("water_on_map_outlines", &mut water);
    let scale = 1i32 << data.scale;
    let (start_x, start_z) = (data.center[0] / scale - 64, data.center[1] / scale - 64);
    let y = g.settings.sea_level;
    let zseed = zoom_seed(world.seed());
    let mut ctx = Ctx::cached();
    let mut cache: HashMap<(i32, i32, i32), BiomeId> = HashMap::new();
    let mut noise = |qx: i32, qy: i32, qz: i32| *cache.entry((qx, qy, qz)).or_insert_with(|| g.source.noise_biome(&g.rs, &mut ctx, qx, qy, qz));
    let mut watery = vec![false; 128 * 128];
    for row in 0..128 {
        for column in 0..128 {
            let b = block_biome(zseed, (start_x + column) * scale, y, (start_z + row) * scale, &mut noise);
            watery[(row * 128 + column) as usize] = water.contains(&b);
        }
    }
    let at = |x: i32, z: i32| watery[(z * 128 + x) as usize];
    for mx in 1..127 {
        for mz in 1..127 {
            let mut count = 0;
            for dx in -1..2 {
                for dz in -1..2 {
                    if (dx != 0 || dz != 0) && at(mx + dx, mz + dz) {
                        count += 1;
                    }
                }
            }
            let mut brightness = LOWEST;
            let mut color = 0;
            if at(mx, mz) {
                color = ORANGE;
                if count > 7 && mz % 2 == 0 {
                    match (mx + (crate::game::mob::sin(mz as f32) * 7.0) as i32) / 8 % 5 {
                        0 | 4 => brightness = LOW,
                        1 | 3 => brightness = NORMAL,
                        2 => brightness = HIGH,
                        _ => {}
                    }
                } else if count > 7 {
                    color = 0;
                } else if count > 5 {
                    brightness = NORMAL;
                } else if count > 1 {
                    brightness = LOW;
                }
            } else if count > 0 {
                color = BROWN;
                brightness = if count > 3 { NORMAL } else { LOWEST };
            }
            if color != 0 {
                data.set_color(mx as usize, mz as usize, color << 2 | brightness);
            }
        }
    }
}
