//! Placed features: a configured feature plus the placement modifiers that turn one origin
//! into the positions it is placed at (`PlacedFeature`, `FeaturePlacer`).

use super::super::biome;
use super::super::providers::{HeightP, IntP};
use super::super::rand::Random;
use super::level::*;
use super::predicate::*;
use super::survive::Only;
use super::{Feature, Features};
use serde_json::Value;
use std::sync::Arc;

pub struct Placed {
    /// Registry id (for the biome check), if the placed feature is a registry entry.
    pub id: Option<u32>,
    pub feature: Arc<Feature>,
    pub mods: Vec<Modifier>,
}

impl Placed {
    /// `Biome.getFeaturePlacementDomainInChunk`.
    pub fn reach(&self) -> Option<(i32, i32)> {
        self.mods.iter().try_fold((0, 0), |d, m| m.reach(d))
    }
}

pub enum Modifier {
    Count(IntP),
    InSquare,
    Heightmap(Hm),
    HeightRange(HeightP),
    Biome,
    /// Only in these biomes (features no biome lists, `added`).
    In([u64; 4]),
    /// Not where a feature could reach out of the region: at most 8 blocks out of its
    /// middle chunk (features written by plugins, whose offsets nobody has tried).
    Near,
    Rarity(i32),
    Predicate(BlockPred),
    Offset(IntP, IntP, IntP),
    WaterDepth(i32),
    Scan { dir: Dir, target: BlockPred, allowed: BlockPred, max: i32 },
    EveryLayer(IntP),
    NoiseCount { ratio: i32, factor: f64, offset: f64 },
    NoiseThreshold { level: f64, below: i32, above: i32 },
    SurfaceRelative { hm: Hm, min: i32, max: i32 },
    Fixed(Vec<P>),
    Chance(f32),
    OneOf(Vec<Modifier>),
    Cuboid { xz: IntP, y: IntP, edges: bool, interior: bool },
}

impl Modifier {
    pub fn parse(v: &Value) -> R<Modifier> {
        Ok(match ty(v) {
            "count" => Modifier::Count(IntP::parse(field(v, "count")?)?),
            "in_square" => Modifier::InSquare,
            "heightmap" => Modifier::Heightmap(Hm::from_name(str_of(v, "heightmap")?).ok_or("bad heightmap")?),
            "height_range" => Modifier::HeightRange(HeightP::parse(field(v, "height")?)?),
            "biome" => Modifier::Biome,
            "rarity_filter" => Modifier::Rarity(int(v, "chance")?),
            "block_predicate_filter" => Modifier::Predicate(BlockPred::parse(field(v, "predicate")?)?),
            "offset" => Modifier::Offset(
                IntP::parse(v.get("x").unwrap_or(&Value::from(0)))?,
                IntP::parse(v.get("y").unwrap_or(&Value::from(0)))?,
                IntP::parse(v.get("z").unwrap_or(&Value::from(0)))?,
            ),
            "surface_water_depth_filter" => Modifier::WaterDepth(int(v, "max_water_depth")?),
            "environment_scan" => Modifier::Scan {
                dir: dir(v, "direction_of_search")?,
                target: BlockPred::parse(field(v, "target_condition")?)?,
                allowed: match v.get("allowed_search_condition") {
                    Some(a) => BlockPred::parse(a)?,
                    None => BlockPred::True,
                },
                max: int(v, "max_steps")?,
            },
            "count_on_every_layer" => Modifier::EveryLayer(IntP::parse(field(v, "count")?)?),
            "noise_based_count" => Modifier::NoiseCount {
                ratio: int(v, "noise_to_count_ratio")?,
                factor: field(v, "noise_factor")?.as_f64().ok_or("noise_factor")?,
                offset: v.get("noise_offset").and_then(|x| x.as_f64()).unwrap_or(0.0),
            },
            "noise_threshold_count" => Modifier::NoiseThreshold {
                level: field(v, "noise_level")?.as_f64().ok_or("noise_level")?,
                below: int(v, "below_noise")?,
                above: int(v, "above_noise")?,
            },
            "surface_relative_threshold_filter" => Modifier::SurfaceRelative {
                hm: Hm::from_name(str_of(v, "heightmap")?).ok_or("bad heightmap")?,
                min: int_or(v, "min_inclusive", i32::MIN),
                max: int_or(v, "max_inclusive", i32::MAX),
            },
            "fixed_placement" => Modifier::Fixed(field(v, "positions")?.as_array().ok_or("positions")?.iter().map(|p| vec3(Some(p))).collect::<R<_>>()?),
            "random_chance" => Modifier::Chance(float(v, "chance")?),
            "randomly_selected" => Modifier::OneOf(field(v, "placements")?.as_array().ok_or("placements")?.iter().map(Modifier::parse).collect::<R<_>>()?),
            "cuboid" => Modifier::Cuboid {
                xz: IntP::parse(field(v, "xz_size")?)?,
                y: IntP::parse(field(v, "y_size")?)?,
                edges: bool_or(v, "include_edges", true),
                interior: bool_or(v, "include_interior", true),
            },
            t => return Err(format!("unknown placement modifier {t}")),
        })
    }

    /// `PlacementModifier.modifyXzDomain`: how far from the corner of its chunk a place may lie, along x or z, that
    /// this makes of one within these bounds (None: numbers in the wrong order, vanilla breaks at them).
    fn reach(&self, (lo, hi): (i32, i32)) -> Option<(i32, i32)> {
        let around = |m: (i32, i32), e: (i32, i32)| (m.0.min(e.0), m.1.max(e.1));
        let (lo, hi) = match self {
            Modifier::InSquare | Modifier::EveryLayer(_) => (lo, hi.wrapping_add(15)),
            Modifier::Offset(x, _, z) => {
                let (least, most) = around(x.ends(), z.ends());
                (lo.wrapping_add(least), hi.wrapping_add(most))
            }
            Modifier::Fixed(at) => at.iter().map(|p| (p.x & 15, p.z & 15)).fold((i32::MAX, i32::MIN), |m, (x, z)| around(m, ((lo & !15) + x.min(z), (hi & !15) + x.max(z)))),
            Modifier::OneOf(of) => {
                let mut all = (i32::MAX, i32::MIN);
                for m in of {
                    all = around(all, m.reach((lo, hi))?);
                }
                all
            }
            Modifier::Cuboid { xz, .. } => (lo, hi.wrapping_add(xz.ends().1).wrapping_sub(1)),
            _ => (lo, hi),
        };
        (lo <= hi).then_some((lo, hi))
    }

    /// `PlacementModifier.modify`.
    fn modify(&self, f: &Features, l: &Region, top: Option<u32>, r: &mut Random, p: P, out: &mut Vec<P>) {
        match self {
            Modifier::Count(c) => {
                let n = c.sample(r);
                for _ in 0..n {
                    out.push(p);
                }
            }
            Modifier::InSquare => {
                let x = r.next_int_bound(16) + p.x;
                let z = r.next_int_bound(16) + p.z;
                out.push(P::new(x, p.y, z));
            }
            Modifier::Heightmap(h) => {
                let y = l.height_at(*h, p.x, p.z);
                if y > l.min_y {
                    out.push(p.at_y(y));
                }
            }
            Modifier::HeightRange(h) => out.push(p.at_y(h.sample(r, &l.anchors))),
            Modifier::Biome => {
                // Vanilla stops the server here: a biome check only works on a biome's own
                // features, not on one inside another. Flint leaves it out.
                let Some(top) = top else {
                    out.push(p);
                    return;
                };
                #[cfg(test)]
                if super::super::rand::TRACE_RNG.with(|t| t.get()) {
                    eprintln!("BIOME {} {} {} {} {}", p.x, p.y, p.z, crate::data::blocks::registry().biomes[l.biome(p) as usize].0, l.biome_in(p, &f.biomes_with(top)));
                }
                if l.biome_in(p, &f.biomes_with(top)) {
                    out.push(p);
                }
            }
            Modifier::In(set) => {
                if l.biome_in(p, set) {
                    out.push(p);
                }
            }
            Modifier::Near => {
                if (l.cx * 16 - 8..l.cx * 16 + 24).contains(&p.x) && (l.cz * 16 - 8..l.cz * 16 + 24).contains(&p.z) {
                    out.push(p);
                }
            }
            Modifier::Rarity(c) => {
                if r.next_float() < 1.0 / *c as f32 {
                    out.push(p);
                }
            }
            Modifier::Predicate(pr) => {
                if pr.test(l, p) {
                    out.push(p);
                }
            }
            Modifier::Offset(x, y, z) => {
                let dx = x.sample(r);
                let dy = y.sample(r);
                let dz = z.sample(r);
                out.push(p.offset(dx, dy, dz));
            }
            Modifier::WaterDepth(max) => {
                let floor = l.height_at(Hm::OceanFloor, p.x, p.z);
                let surface = l.height_at(Hm::WorldSurface, p.x, p.z);
                if surface - floor <= *max {
                    out.push(p);
                }
            }
            Modifier::Scan { dir, target, allowed, max } => {
                let scan = if target.is_of_state() && allowed.is_of_state() { scan } else { scan_by_steps };
                out.extend(scan(l, p, *dir, target, allowed, *max));
            }
            Modifier::EveryLayer(c) => {
                let mut layer = 0;
                loop {
                    let mut found = false;
                    let mut i = 0;
                    while i < c.sample(r) {
                        let x = r.next_int_bound(16) + p.x;
                        let z = r.next_int_bound(16) + p.z;
                        let start = l.height_at(Hm::MotionBlocking, x, z);
                        if let Some(y) = on_ground_y(l, x, start, z, layer) {
                            out.push(P::new(x, y, z));
                            found = true;
                        }
                        i += 1;
                    }
                    layer += 1;
                    if !found {
                        break;
                    }
                }
            }
            Modifier::NoiseCount { ratio, factor, offset } => {
                let n = biome::info_noise(p.x as f64 / factor, p.z as f64 / factor) as f64;
                let count = ((n + offset) * *ratio as f64).ceil() as i32;
                for _ in 0..count {
                    out.push(p);
                }
            }
            Modifier::NoiseThreshold { level, below, above } => {
                let n = biome::info_noise(p.x as f64 / 200.0, p.z as f64 / 200.0) as f64;
                let count = if n < *level { *below } else { *above };
                for _ in 0..count {
                    out.push(p);
                }
            }
            Modifier::SurfaceRelative { hm, min, max } => {
                let surface = l.height_at(*hm, p.x, p.z) as i64;
                if surface + *min as i64 <= p.y as i64 && p.y as i64 <= surface + *max as i64 {
                    out.push(p);
                }
            }
            Modifier::Fixed(list) => {
                for q in list {
                    if q.x >> 4 == p.x >> 4 && q.z >> 4 == p.z >> 4 {
                        out.push(*q);
                    }
                }
            }
            Modifier::Chance(c) => {
                if r.next_float() < *c {
                    out.push(p);
                }
            }
            Modifier::Cuboid { xz, y, edges, interior } => {
                let height = y.sample(r);
                let width = xz.sample(r);
                let length = xz.sample(r);
                for x in 0..width {
                    let xf = x == 0 || x == width - 1;
                    for yy in 0..height {
                        let yf = yy == 0 || yy == height - 1;
                        for z in 0..length {
                            let zf = z == 0 || z == length - 1;
                            if (*edges || (!xf || !yf) && (!zf || !yf) && (!xf || !zf)) && (*interior || xf || yf || zf) {
                                out.push(p.offset(x, yy, z));
                            }
                        }
                    }
                }
            }
            Modifier::OneOf(list) => {
                let m = &list[r.next_int_bound(list.len() as i32) as usize];
                m.modify(f, l, top, r, p, out);
            }
        }
    }
}

/// `EnvironmentScanPlacement`: the first place in a direction that is what is looked for.
pub(super) fn scan_by_steps(l: &Region, p: P, dir: Dir, target: &BlockPred, allowed: &BlockPred, max: i32) -> Option<P> {
    let mut q = p;
    if !allowed.test(l, q) {
        return None;
    }
    for _ in 0..max {
        if target.test(l, q) {
            return Some(q);
        }
        q = q.rel(dir);
        if l.is_outside_build_height(q.y) {
            return None;
        }
        if !allowed.test(l, q) {
            break;
        }
    }
    target.test(l, q).then_some(q)
}

/// `scan_by_steps` for conditions that ask only what block there is: nearly all of a way is through one kind,
/// so each is asked about a block only where that is another one than the one before.
pub(super) fn scan(l: &Region, p: P, dir: Dir, target: &BlockPred, allowed: &BlockPred, max: i32) -> Option<P> {
    let mut last = None;
    let mut look = |q: P| {
        let s = l.get(q);
        match last {
            Some((of, says)) if of == s => says,
            _ => {
                let says = (allowed.test(&Only(s), q), target.test(&Only(s), q));
                last = Some((s, says));
                says
            }
        }
    };
    let mut q = p;
    let (mut goes_on, mut found) = look(q);
    if !goes_on {
        return None;
    }
    for _ in 0..max {
        if found {
            return Some(q);
        }
        q = q.rel(dir);
        if l.is_outside_build_height(q.y) {
            return None;
        }
        (goes_on, found) = look(q);
        if !goes_on {
            break;
        }
    }
    found.then_some(q)
}

/// `CountOnEveryLayerPlacement.findOnGroundYPosition`.
fn on_ground_y(l: &Region, x: i32, start: i32, z: i32, layer: i32) -> Option<i32> {
    let b = blocks();
    let empty = |s: u16| is_air(s) || block_of(s) == b.water || block_of(s) == b.lava;
    let mut cur_layer = 0;
    let mut current = l.get(P::new(x, start, z));
    let mut y = start;
    while y >= l.min_y + 1 {
        let below = l.get(P::new(x, y - 1, z));
        if !empty(below) && empty(current) && block_of(below) != b.bedrock {
            if cur_layer == layer {
                return Some(y);
            }
            cur_layer += 1;
        }
        current = below;
        y -= 1;
    }
    None
}

impl Placed {
    /// `FeaturePlacer.place`: modifiers applied depth first, the feature placed at every
    /// position the last modifier gives.
    pub fn place(&self, f: &Features, l: &mut Region, r: &mut Random, origin: P, biome_check: bool) -> bool {
        let top = if biome_check { self.id } else { None };
        if self.mods.is_empty() {
            return self.feature.place(f, l, r, origin);
        }
        let mut placed = false;
        let mut stack: Vec<(P, usize)> = vec![(origin, 0)];
        let mut out = Vec::new();
        while let Some((p, i)) = stack.pop() {
            out.clear();
            self.mods[i].modify(f, l, top, r, p, &mut out);
            if i + 1 < self.mods.len() {
                for &q in out.iter().rev() {
                    stack.push((q, i + 1));
                }
            } else {
                let positions = std::mem::take(&mut out);
                for &q in &positions {
                    placed |= self.feature.place(f, l, r, q);
                }
                out = positions;
            }
        }
        placed
    }
}
