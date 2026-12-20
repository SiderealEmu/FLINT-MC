//! Features that place structure templates: `TemplateFeature` (desert wells, sulfur springs)
//! and `FossilFeature` (fossils).

use super::super::rand::Random;
use super::level::*;
use super::predicate::*;
use super::{Feature, Features, Place, pick_weighted, weighted};
use crate::world::worldgen::structure::bb::BoundingBox;
use crate::world::worldgen::structure::piece::{Mirror, ROTATIONS, Rotation};
use crate::world::worldgen::structure::template::{self, Processor, Settings};
use serde_json::Value;
use std::sync::Arc;

pub fn parse(t: &str, v: &Value) -> R<Option<Arc<Feature>>> {
    Ok(Some(match t {
        "template" => Arc::new(TemplateFeature {
            templates: weighted(field(v, "templates")?, |e| {
                let id = field(e, "id")?.as_str().ok_or("template id")?.to_string();
                let rotations = match e.get("rotations") {
                    Some(Value::Array(a)) => {
                        a.iter().map(|r| r.as_str().and_then(rotation_by_name).ok_or_else(|| "rotation".to_string())).collect::<R<Vec<_>>>()?
                    }
                    _ => ROTATIONS.to_vec(),
                };
                Ok(Entry { id, rotations })
            })?,
            processors: match v.get("processors") {
                Some(p) => template::processor_list(p)?,
                None => Vec::new(),
            },
        }),
        "fossil" => {
            let ids = |k: &str| -> R<Vec<String>> {
                field(v, k)?.as_array().ok_or(k.to_string())?.iter().map(|s| s.as_str().map(str::to_string).ok_or(k.to_string())).collect()
            };
            let (fossils, overlays) = (ids("fossil_structures")?, ids("overlay_structures")?);
            if fossils.is_empty() || fossils.len() != overlays.len() {
                return Err("Fossil structure lists must be equal lengths".into());
            }
            Arc::new(Fossil {
                fossils,
                overlays,
                fossil_processors: template::processor_list(field(v, "fossil_processors")?)?,
                overlay_processors: template::processor_list(field(v, "overlay_processors")?)?,
                max_empty_corners: int(v, "max_empty_corners_allowed")?,
            })
        }
        _ => return Ok(None),
    }))
}

/// `Rotation.CODEC` (serialized names).
fn rotation_by_name(s: &str) -> Option<Rotation> {
    Some(match s {
        "none" => Rotation::None,
        "clockwise_90" => Rotation::Cw90,
        "180" => Rotation::Cw180,
        "counterclockwise_90" => Rotation::Ccw90,
        _ => return None,
    })
}

struct Entry {
    id: String,
    rotations: Vec<Rotation>,
}

struct TemplateFeature {
    templates: Vec<(Entry, i32)>,
    processors: Vec<Arc<Processor>>,
}

impl Place for TemplateFeature {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, p: P) -> bool {
        let Some(e) = pick_weighted(&self.templates, r) else { return false };
        let rot = e.rotations[r.next_int_bound(e.rotations.len() as i32) as usize];
        let t = template::get(&e.id);
        // getRotatedOffset: the template's half size along the rotated negative x and z axes.
        let (wx, _, wz) = rot.rotate(Dir::West).step();
        let (nx, _, nz) = rot.rotate(Dir::North).step();
        let (hx, hz) = (t.size.x / 2, t.size.z / 2);
        let pos = p.offset(wx * hx + nx * hz, 0, wz * hx + nz * hz);
        let s = Settings { rotation: rot, shared_random: true, processors: self.processors.clone(), ..Default::default() };
        #[cfg(test)]
        SCAN.lock().unwrap().push(format!("template {} {} {} {}", e.id, pos.x, pos.y, pos.z));
        t.place_in_world(l, pos, pos, &s, r, 3)
    }
}

struct Fossil {
    fossils: Vec<String>,
    overlays: Vec<String>,
    fossil_processors: Vec<Arc<Processor>>,
    overlay_processors: Vec<Arc<Processor>>,
    max_empty_corners: i32,
}

impl Place for Fossil {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, p: P) -> bool {
        let rot = Rotation::random(r);
        let i = r.next_int_bound(self.fossils.len() as i32) as usize;
        let base = template::get(&self.fossils[i]);
        let overlay = template::get(&self.overlays[i]);
        let (cx, cz) = (p.x >> 4 << 4, p.z >> 4 << 4);
        let bb = BoundingBox::new(cx - 16, l.min_y, cz - 16, cx + 15 + 16, l.max_y(), cz + 15 + 16);
        let mut s = Settings { rotation: rot, bb: Some(bb), shared_random: true, ..Default::default() };
        let size = base.size_rotated(rot);
        let low = p.offset(-size.x / 2, 0, -size.z / 2);
        let mut lowest = p.y;
        for x in 0..size.x {
            for z in 0..size.z {
                lowest = lowest.min(l.height_at(Hm::OceanFloorWg, low.x + x, low.z + z));
            }
        }
        let y = (lowest - 15 - r.next_int_bound(10)).max(l.min_y + 10);
        let target = base.zero_position_with_transform(low.at_y(y), Mirror::None, rot);
        if empty_corners(l, &base.bounding_box_for(&s, target)) > self.max_empty_corners {
            return false;
        }
        #[cfg(test)]
        SCAN.lock().unwrap().push(format!("fossil {} {} {} {}", self.fossils[i], target.x, target.y, target.z));
        s.processors = self.fossil_processors.clone();
        base.place_in_world(l, target, target, &s, r, 260);
        s.processors = self.overlay_processors.clone();
        overlay.place_in_world(l, target, target, &s, r, 260);
        true
    }
}

/// `countEmptyCorners`: corners that are air, lava or water.
fn empty_corners(l: &Region, bb: &BoundingBox) -> i32 {
    let b = blocks();
    let mut n = 0;
    for x in [bb.min_x, bb.max_x] {
        for y in [bb.min_y, bb.max_y] {
            for z in [bb.min_z, bb.max_z] {
                let s = l.get(P::new(x, y, z));
                let k = block_of(s);
                if is_air(s) || k == b.lava || k == b.water {
                    n += 1;
                }
            }
        }
    }
    n
}

#[cfg(test)]
pub static SCAN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

#[cfg(test)]
mod scan {
    use super::super::super::biome::{self, Source};
    use super::super::super::terrain::{Generator, Proto};
    use std::collections::HashMap;

    /// Lists template features placed around FLINT_SCAN=cx,cz (seed 12345), for picking test centers.
    #[test]
    #[ignore]
    fn scan_template_features() {
        let c = std::env::var("FLINT_SCAN").unwrap_or("-140,32".into());
        let (x, z) = c.split_once(',').unwrap();
        let (x, z): (i32, i32) = (x.parse().unwrap(), z.parse().unwrap());
        let g = Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), 12345, -64, 384).unwrap();
        let n: i32 = std::env::var("FLINT_SCAN_N").ok().and_then(|v| v.parse().ok()).unwrap_or(16);
        let mut protos: HashMap<(i32, i32), Proto> = HashMap::new();
        for dz in -n - 1..=n + 1 {
            for dx in -n - 1..=n + 1 {
                protos.insert((x + dx, z + dz), g.generate(x + dx, z + dz));
            }
        }
        for dz in -n..=n {
            for dx in -n..=n {
                let (cx, cz) = (x + dx, z + dz);
                let mut taken: Vec<Proto> = Vec::new();
                for oz in -1..=1 {
                    for ox in -1..=1 {
                        taken.push(protos.remove(&(cx + ox, cz + oz)).unwrap());
                    }
                }
                g.decorate(taken.iter_mut().collect(), None);
                for p in taken {
                    protos.insert((p.cx, p.cz), p);
                }
            }
        }
        for l in super::SCAN.lock().unwrap().iter() {
            eprintln!("{l}");
        }
    }

    /// Chunks (seed 12345) whose desert well passes its rarity filter in a desert column.
    #[test]
    #[ignore]
    fn scan_desert_wells() {
        use super::super::super::rand::Random;
        let src = Source::MultiNoise(biome::preset("overworld").unwrap());
        let g = Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), 12345, -64, 384).unwrap();
        let dec = super::super::Decorator::new(&src);
        let id = super::super::placed_id("desert_well");
        let (step, i) = dec.steps.iter().enumerate().find_map(|(s, (_, m))| m.get(&id).map(|&i| (s, i))).unwrap();
        let desert = crate::data::blocks::registry().biomes.iter().position(|b| b.0.ends_with(":desert") || b.0 == "desert").unwrap() as u8;
        let r = 400;
        for cz in -r..r {
            for cx in -r..r {
                let mut random = Random::worldgen_xoro(0);
                let d = random.set_decoration_seed(12345, cx * 16, cz * 16);
                random.set_feature_seed(d, i, step as i32);
                if random.next_float() < 1.0 / 1000.0 {
                    let nb = g.noise_biomes(cx, cz);
                    if (28..44).any(|qy| nb.get(2, qy, 2) == desert) {
                        eprintln!("well candidate {cx},{cz}");
                    }
                }
            }
        }
    }
}
