//! `/locate` (vanilla `LocateCommand`): structures (`ChunkGenerator.findNearestMapStructure`)
//! and biomes (`BiomeSource.findClosestBiome3d`) from the world generator, points of
//! interest from the blocks of loaded chunks.

use super::*;
use crate::world::worldgen::sampler::Ctx;
use crate::world::worldgen::structure::{self, Placement};

fn full(s: &str) -> String {
    if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") }
}

fn strip(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

/// Entries of a data pack tag (nested tags followed), or None if there is no such tag.
pub(super) fn tag_entries(kind: &str, tag: &str) -> Option<Vec<String>> {
    fn walk(kind: &str, tag: &str, out: &mut Vec<String>, depth: u32) -> bool {
        if let Some(list) = crate::command::args::builtin_tag(kind, tag) {
            for n in list {
                if !out.iter().any(|o| o == n) {
                    out.push(n.to_string());
                }
            }
            return true;
        }
        let Some(j) = crate::data::items::datapack_json(&format!("tags/{kind}/{}", strip(tag))) else { return false };
        for e in j.get("values").and_then(|v| v.as_array()).into_iter().flatten() {
            let n = e.as_str().or_else(|| e.get("id").and_then(|x| x.as_str())).unwrap_or("");
            match n.strip_prefix('#') {
                Some(t) if depth < 16 => {
                    walk(kind, t, out, depth + 1);
                }
                Some(_) => {}
                None => {
                    let n = full(n);
                    if !out.contains(&n) {
                        out.push(n);
                    }
                }
            }
        }
        true
    }
    let mut out = Vec::new();
    walk(kind, tag, &mut out, 0).then_some(out)
}

/// Vanilla `Mth.outFromOrigin`: origin, then alternately above and below by `step`.
fn out_from_origin(origin: i32, lo: i32, hi: i32, step: i32) -> Vec<i32> {
    let c = origin.clamp(lo, hi);
    let mut out = Vec::new();
    let mut cur = c;
    loop {
        let d = (c - cur).abs();
        if !(c - d >= lo || c + d <= hi) {
            break;
        }
        out.push(cur);
        let neg = cur <= c;
        let up = c + d + step <= hi;
        let mut next = c + d + step;
        if !neg || !up {
            let attempt = c - d - if neg { step } else { 0 };
            if attempt >= lo {
                next = attempt;
            }
        }
        cur = next;
    }
    out
}

/// Vanilla `BlockPos.spiralAround(ZERO, radius, EAST, SOUTH)` as (x, z) offsets.
fn spiral(radius: i32) -> impl Iterator<Item = (i32, i32)> {
    const DIRS: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
    let legs = 4 * radius;
    let (mut leg, mut leg_size, mut leg_index) = (-1i32, 0i32, 0i32);
    let (mut x, mut z) = (0, 1);
    std::iter::from_fn(move || {
        let d = DIRS[((leg + 4) % 4) as usize];
        x += d.0;
        z += d.1;
        if leg_index >= leg_size {
            if leg >= legs {
                return None;
            }
            leg += 1;
            leg_index = 0;
            leg_size = leg / 2 + 1;
        }
        leg_index += 1;
        Some((x, z))
    })
}

impl Sim {
    pub(super) fn cmd_locate(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        match a.path().get(1).copied().unwrap_or("") {
            "structure" => self.locate_structure(a, src),
            "biome" => self.locate_biome(a, src),
            _ => self.locate_poi(a, src),
        }
    }

    /// A `resource_or_tag` argument: (printable name, member ids, was a tag).
    fn resource_or_tag(&self, a: &Args, name: &str, kind: &str, registry: &str, exists: impl Fn(&str) -> bool) -> CResult<(String, Vec<String>, bool)> {
        match a.get(name) {
            Some(Arg::TagId(t)) => match tag_entries(kind, t) {
                Some(list) => Ok((format!("#{}", full(t)), list, true)),
                None => Err(CmdError::tr("argument.resource_tag.not_found", vec![Text::plain(full(t)), Text::plain(registry)])),
            },
            Some(Arg::Id(id)) if exists(id) => Ok((full(id), vec![full(id)], false)),
            Some(Arg::Id(id)) => Err(CmdError::tr("argument.resource.not_found", vec![Text::plain(full(id)), Text::plain(registry)])),
            _ => Err(CmdError::key("argument.id.invalid")),
        }
    }

    /// Vanilla `showLocateResult`: the message, with the distance as the result.
    fn locate_result(&mut self, src: &Source, key: &str, name: String, origin: [i32; 3], found: [i32; 3], include_y: bool) -> i32 {
        let distance = if include_y {
            let d = [(found[0] - origin[0]) as f64, (found[1] - origin[1]) as f64, (found[2] - origin[2]) as f64];
            ((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]) as f32).sqrt().floor() as i32
        } else {
            let (dx, dz) = (found[0] - origin[0], found[2] - origin[2]);
            ((dx * dx + dz * dz) as f32).sqrt().floor() as i32
        };
        let y = if include_y { found[1].to_string() } else { "~".to_string() };
        let coords = Text::tr("chat.square_brackets", vec![Text::tr("chat.coordinates", vec![Text::plain(found[0].to_string()), Text::plain(y.clone()), Text::plain(found[2].to_string())])])
            .color("green")
            .suggest(&format!("/tp @s {} {} {}", found[0], y, found[2]))
            .hover(Text::key("chat.coordinates.tooltip"));
        self.ok(src, Text::tr(key, vec![Text::plain(name), coords, Text::plain(distance.to_string())]), false);
        distance
    }

    fn origin_of(src: &Source) -> [i32; 3] {
        [src.pos[0].floor() as i32, src.pos[1].floor() as i32, src.pos[2].floor() as i32]
    }

    fn locate_structure(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let reg = structure::registry();
        let (printable, ids, tag) = self.resource_or_tag(a, "structure", "worldgen/structure", "minecraft:worldgen/structure", |id| reg.def(id).is_some())?;
        let wanted: Vec<usize> = ids.iter().filter_map(|id| reg.def(id)).collect();
        let origin = Self::origin_of(src);
        let started = std::time::Instant::now();
        let world = self.world.clone();
        let found = world.generator().and_then(|g| find_nearest_structure(g, &wanted, origin, 100));
        let Some((pos, d)) = found else {
            return Err(CmdError::tr("commands.locate.structure.not_found", vec![Text::plain(printable)]));
        };
        let name = if tag { format!("{printable} (minecraft:{})", reg.defs[d].id) } else { printable };
        log::info!("Locating element {name} took {} ms", started.elapsed().as_millis());
        Ok(self.locate_result(src, "commands.locate.structure.success", name, origin, pos, false))
    }

    fn locate_biome(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let r = registry();
        let (printable, ids, tag) = self.resource_or_tag(a, "biome", "worldgen/biome", "minecraft:worldgen/biome", |id| r.biome(id).is_some())?;
        let allowed: Vec<u8> = ids.iter().filter_map(|id| r.biome(id)).collect();
        let origin = Self::origin_of(src);
        let started = std::time::Instant::now();
        let (lo, hi) = (MIN_Y + 1, MIN_Y + crate::world::HEIGHT);
        let found = match self.world.generator() {
            Some(g) => {
                let possible = g.source.possible_biomes();
                let candidates: Vec<u8> = possible.into_iter().filter(|b| allowed.contains(b)).collect();
                let mut hit = None;
                if !candidates.is_empty() {
                    let ys = out_from_origin(origin[1], lo, hi, 64);
                    let mut ctx = Ctx::cached();
                    'search: for (sx, sz) in spiral(6400 / 32) {
                        let (x, z) = (origin[0] + sx * 32, origin[2] + sz * 32);
                        for &y in &ys {
                            let b = g.source.noise_biome(&g.rs, &mut ctx, x >> 2, y >> 2, z >> 2);
                            if candidates.contains(&b) {
                                hit = Some(([x, y, z], b));
                                break 'search;
                            }
                        }
                    }
                }
                hit
            }
            // Superflat: one biome everywhere (`FixedBiomeSource`).
            None => {
                let b = self.world.with_loaded_chunk(ChunkPos::of_block(origin[0], origin[2]), |c| c.biome_at(origin[0] & 15, (origin[1] - MIN_Y).clamp(0, crate::world::HEIGHT - 1), origin[2] & 15));
                b.filter(|b| allowed.contains(b)).map(|b| ([origin[0], origin[1].clamp(lo, hi), origin[2]], b))
            }
        };
        let Some((pos, b)) = found else {
            return Err(CmdError::tr("commands.locate.biome.not_found", vec![Text::plain(printable)]));
        };
        let name = if tag { format!("{printable} (minecraft:{})", r.biomes[b as usize].0) } else { printable };
        log::info!("Locating element {name} took {} ms", started.elapsed().as_millis());
        Ok(self.locate_result(src, "commands.locate.biome.success", name, origin, pos, true))
    }

    fn locate_poi(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let (printable, ids, tag) = self.resource_or_tag(a, "poi", "point_of_interest_type", "minecraft:point_of_interest_type", |id| poi_blocks(strip(id)).is_some())?;
        let types: Vec<(String, Vec<u16>)> = ids.iter().filter_map(|id| Some((full(id), poi_blocks(strip(id))?))).collect();
        let origin = Self::origin_of(src);
        let started = std::time::Instant::now();
        let Some((pos, ty)) = self.find_closest_poi(&types, origin, 256) else {
            return Err(CmdError::tr("commands.locate.poi.not_found", vec![Text::plain(printable)]));
        };
        let name = if tag { format!("{printable} ({ty})") } else { printable };
        log::info!("Locating element {name} took {} ms", started.elapsed().as_millis());
        Ok(self.locate_result(src, "commands.locate.poi.success", name, origin, pos, false))
    }

    /// Vanilla `PoiManager.findClosestWithType`: the nearest point of interest within
    /// `radius` (by squared distance), looked for in the loaded chunks' blocks.
    fn find_closest_poi(&self, types: &[(String, Vec<u16>)], origin: [i32; 3], radius: i32) -> Option<([i32; 3], String)> {
        let r2 = (radius as i64) * (radius as i64);
        let (cr, ocx, ocz) = (radius / 16 + 1, origin[0] >> 4, origin[2] >> 4);
        let mut best: Option<(i64, [i32; 3], usize)> = None;
        for cz in ocz - cr..=ocz + cr {
            for cx in ocx - cr..=ocx + cr {
                self.world.with_loaded_chunk(ChunkPos { x: cx, z: cz }, |c| {
                    for (s, sec) in c.sections.iter().enumerate() {
                        if !types.iter().any(|(_, states)| states.iter().any(|&st| may_contain(&sec.blocks, st))) {
                            continue;
                        }
                        for i in 0..4096usize {
                            let st = sec.blocks.get(i);
                            let Some(t) = types.iter().position(|(_, states)| states.contains(&st)) else { continue };
                            let p = [cx * 16 + (i & 15) as i32, MIN_Y + s as i32 * 16 + (i >> 8) as i32, cz * 16 + ((i >> 4) & 15) as i32];
                            let d = [(p[0] - origin[0]) as i64, (p[1] - origin[1]) as i64, (p[2] - origin[2]) as i64];
                            let d2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                            if d2 <= r2 && best.is_none_or(|b| d2 < b.0) {
                                best = Some((d2, p, t));
                            }
                        }
                    }
                });
            }
        }
        best.map(|(_, p, t)| (p, types[t].0.clone()))
    }
}

/// Whether a section's blocks can hold a state (its palette lists it).
fn may_contain(b: &crate::world::chunk::Blocks, st: u16) -> bool {
    match b {
        crate::world::chunk::Blocks::Single(s) => *s == st,
        crate::world::chunk::Blocks::Paletted { palette, .. } => palette.contains(&st),
    }
}

/// The block states of a point of interest type (vanilla `PoiTypes`).
fn poi_blocks(ty: &str) -> Option<Vec<u16>> {
    let r = registry();
    let all = |names: &[&str]| -> Vec<u16> {
        let mut out = Vec::new();
        for n in names {
            if let Some(b) = r.block(n) {
                out.extend(b.base..b.base + b.state_count());
            }
        }
        out
    };
    let named = |suffix: &str| -> Vec<&'static str> { r.blocks.iter().map(|b| b.name).filter(|n| n.ends_with(suffix)).collect() };
    Some(match ty {
        "armorer" => all(&["blast_furnace"]),
        "butcher" => all(&["smoker"]),
        "cartographer" => all(&["cartography_table"]),
        "cleric" => all(&["brewing_stand"]),
        "farmer" => all(&["composter"]),
        "fisherman" => all(&["barrel"]),
        "fletcher" => all(&["fletching_table"]),
        "leatherworker" => all(&["cauldron", "water_cauldron", "lava_cauldron", "powder_snow_cauldron"]),
        "librarian" => all(&["lectern"]),
        "mason" => all(&["stonecutter"]),
        "shepherd" => all(&["loom"]),
        "toolsmith" => all(&["smithing_table"]),
        "weaponsmith" => all(&["grindstone"]),
        // Beds count by their head half.
        "home" => {
            all(&named("_bed")).into_iter().filter(|&s| r.prop(s, "part") == Some("head")).collect()
        }
        "meeting" => all(&["bell"]),
        "beehive" => all(&["beehive"]),
        "bee_nest" => all(&["bee_nest"]),
        "nether_portal" => all(&["nether_portal"]),
        "lodestone" => all(&["lodestone"]),
        "test_instance" => all(&["test_instance_block"]),
        "lightning_rod" => {
            all(&named("lightning_rod"))
        }
        _ => return None,
    })
}

/// Vanilla `findNearestMapStructure` (without adding references): concentric-ring sets
/// by their ring positions, random-spread sets ring by ring out to `radius` chunks.
fn find_nearest_structure(g: &crate::world::worldgen::terrain::Generator, wanted: &[usize], origin: [i32; 3], radius: i32) -> Option<([i32; 3], usize)> {
    let reg = structure::registry();
    let state = g.structure_state();
    // Placements to scan with the wanted structures they hold, in first-seen order.
    let mut scans: Vec<(usize, Vec<usize>)> = Vec::new();
    for &d in wanted {
        for &s in &state.possible {
            if reg.sets[s].entries.iter().any(|e| e.0 == d) {
                match scans.iter_mut().find(|e| e.0 == s) {
                    Some(e) => e.1.push(d),
                    None => scans.push((s, vec![d])),
                }
            }
        }
    }
    let generating_at = |set: usize, list: &[usize], cx: i32, cz: i32| -> Option<([i32; 3], usize)> {
        if !state.is_structure_chunk(g, set, cx, cz) {
            return None;
        }
        let start = structure::try_generate(g, set, cx, cz)?;
        if !list.contains(&start.structure) {
            return None;
        }
        let off = reg.sets[set].locate_offset;
        Some(([cx * 16 + off.0, off.1, cz * 16 + off.2], start.structure))
    };
    let dist2 = |p: [i32; 3]| -> f64 {
        let d = [(p[0] - origin[0]) as f64, (p[1] - origin[1]) as f64, (p[2] - origin[2]) as f64];
        d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
    };
    let mut nearest: Option<([i32; 3], usize)> = None;
    let mut best = f64::MAX;
    let mut spread = Vec::new();
    for (set, list) in &scans {
        match reg.sets[*set].placement {
            Placement::Rings { .. } => {
                let Some((positions, _)) = state.ring_positions(g, *set) else { continue };
                let mut closest: Option<([i32; 3], usize)> = None;
                let mut closest_d = f64::MAX;
                for &(cx, cz) in positions {
                    let d = dist2([cx * 16 + 8, 32, cz * 16 + 8]);
                    if closest.is_none() || d < closest_d {
                        if let Some(hit) = generating_at(*set, list, cx, cz) {
                            closest = Some(hit);
                            closest_d = d;
                        }
                    }
                }
                if let Some(hit) = closest {
                    let d = dist2(hit.0);
                    if d < best {
                        best = d;
                        nearest = Some(hit);
                    }
                }
            }
            Placement::Spread { .. } => spread.push((*set, list.clone())),
            Placement::Origin => {}
        }
    }
    let (ocx, ocz) = (origin[0] >> 4, origin[2] >> 4);
    for r in 0..=radius {
        let mut found = false;
        for (set, list) in &spread {
            let Placement::Spread { spacing, .. } = reg.sets[*set].placement else { continue };
            let mut hit = None;
            'ring: for x in -r..=r {
                let x_edge = x == -r || x == r;
                for z in -r..=r {
                    if x_edge || z == -r || z == r {
                        let (cx, cz) = state.spread_chunk(&reg.sets[*set], ocx + spacing * x, ocz + spacing * z);
                        if let Some(h) = generating_at(*set, list, cx, cz) {
                            hit = Some(h);
                            break 'ring;
                        }
                    }
                }
            }
            if let Some(h) = hit {
                found = true;
                let d = dist2(h.0);
                if d < best {
                    best = d;
                    nearest = Some(h);
                }
            }
        }
        if found {
            return nearest;
        }
    }
    nearest
}
