//! `/locate` (vanilla `LocateCommand`): structures (`ChunkGenerator.findNearestMapStructure`)
//! and biomes (`BiomeSource.findClosestBiome3d`) from the world generator, points of
//! interest from their store (mob/poi.rs), loaded or on the disk.

use super::*;
use crate::game::mob::poi::{self, Kind, Record};
use crate::world::worldgen::sampler::Ctx;
use crate::world::worldgen::structure;

fn full(s: &str) -> String {
    if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") }
}

fn strip(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

/// Entries of a data pack tag (nested tags followed), or None if there is no such tag.
pub(in crate::game::sim) fn tag_entries(kind: &str, tag: &str) -> Option<Vec<String>> {
    fn walk(kind: &str, tag: &str, out: &mut Vec<String>, depth: u32) -> bool {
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

/// The structure of these (places in the structure registry) that is nearest to `origin`, and
/// which it is. It asks only the generator, so it may run away from the game thread.
pub(in crate::game::sim) fn nearest_structure(world: &World, wanted: &[usize], origin: [i32; 3]) -> Option<([i32; 3], usize)> {
    // A world made without structures has no structure starts to find.
    let generator = world.structure_generator().filter(|_| world.generates_structures());
    generator.and_then(|g| structure::locate::find_nearest(g, wanted, origin, 100, &mut |_, _| true))
}

/// The nearest place with one of these biomes, and which it is. May run away from the game
/// thread as well.
pub(in crate::game::sim) fn nearest_biome(world: &World, allowed: &[u8], origin: [i32; 3]) -> Option<([i32; 3], u8)> {
    let (lo, hi) = (world.dim().min_y() + 1, world.dim().max_y());
    let Some(g) = world.generator() else {
        // Superflat: one biome everywhere (`FixedBiomeSource`).
        return world.fixed_biome().filter(|b| allowed.contains(b)).map(|b| ([origin[0], origin[1].clamp(lo, hi), origin[2]], b));
    };
    let candidates: Vec<u8> = g.source.possible_biomes().into_iter().filter(|b| allowed.contains(b)).collect();
    if candidates.is_empty() {
        return None;
    }
    let ys = out_from_origin(origin[1], lo, hi, 64);
    let mut ctx = Ctx::cached();
    // (In a land a plugin makes, chunks have to be made to look at.)
    let far = if g.own.is_some() { 512 } else { 6400 };
    for (sx, sz) in spiral(far / 32) {
        let (x, z) = (origin[0] + sx * 32, origin[2] + sz * 32);
        for &y in &ys {
            let b = g.biome_at(&mut ctx, x >> 2, y >> 2, z >> 2);
            if candidates.contains(&b) {
                return Some(([x, y, z], b));
            }
        }
    }
    None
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
        ok!(self, src, Text::tr(key, vec![Text::plain(name), coords, Text::plain(distance.to_string())]), false);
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
        let Some((pos, d)) = nearest_structure(&self.world, &wanted, origin) else {
            return Err(CmdError::tr("commands.locate.structure.not_found", vec![Text::plain(printable)]));
        };
        let name = if tag { format!("{printable} ({})", reg.defs[d].full_id()) } else { printable };
        log::info!("Locating element {name} took {} ms", started.elapsed().as_millis());
        Ok(self.locate_result(src, "commands.locate.structure.success", name, origin, pos, false))
    }

    fn locate_biome(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let r = registry();
        let (printable, ids, tag) = self.resource_or_tag(a, "biome", "worldgen/biome", "minecraft:worldgen/biome", |id| r.biome(id).is_some())?;
        let allowed: Vec<u8> = ids.iter().filter_map(|id| r.biome(id)).collect();
        let origin = Self::origin_of(src);
        let started = std::time::Instant::now();
        let Some((pos, b)) = nearest_biome(&self.world, &allowed, origin) else {
            return Err(CmdError::tr("commands.locate.biome.not_found", vec![Text::plain(printable)]));
        };
        let name = if tag { format!("{printable} ({})", crate::data::start_files::full(r.biomes[b as usize].0)) } else { printable };
        log::info!("Locating element {name} took {} ms", started.elapsed().as_millis());
        Ok(self.locate_result(src, "commands.locate.biome.success", name, origin, pos, true))
    }

    fn locate_poi(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let (printable, ids, tag) = self.resource_or_tag(a, "poi", "point_of_interest_type", "minecraft:point_of_interest_type", |id| Kind::from_name(id).is_some())?;
        let types: Vec<Kind> = ids.iter().filter_map(|id| Kind::from_name(id)).collect();
        let origin = Self::origin_of(src);
        let started = std::time::Instant::now();
        // (What it reads may not be on the disk when the game is played again.)
        let look = self.find_closest_poi(types, origin, 256);
        let found = crate::journal::told(|| look().map(|(pos, kind)| (pos, kind.name().to_string())));
        let Some((pos, ty)) = found.and_then(|(pos, kind)| Some((pos, Kind::from_name(&kind)?))) else {
            return Err(CmdError::tr("commands.locate.poi.not_found", vec![Text::plain(printable)]));
        };
        let name = if tag { format!("{printable} (minecraft:{})", ty.name()) } else { printable };
        log::info!("Locating element {name} took {} ms", started.elapsed().as_millis());
        Ok(self.locate_result(src, "commands.locate.poi.success", name, origin, pos, false))
    }

    /// Vanilla `PoiManager.findClosestWithType`: the nearest point of interest within
    /// `radius` (by squared distance; of two as near the one met first, chunk by chunk). Those of
    /// chunks that are not loaded are read from the disk, the nearest chunks first, for as long
    /// as something nearer can be there. Those at the edge that are half made count as well.
    /// The loaded ones are looked at now; what this returns looks at the others, on any thread.
    pub(in crate::game::sim) fn find_closest_poi(
        &mut self,
        wanted: Vec<Kind>,
        origin: [i32; 3],
        radius: i32,
    ) -> impl FnOnce() -> Option<([i32; 3], Kind)> + Send + use<> {
        let (cr, ocx, ocz) = (radius / 16 + 1, origin[0] >> 4, origin[2] >> 4);
        let mut best = Nearest { wanted, origin, far: (radius as i64).pow(2), nth: usize::MAX, found: None };
        let mut far = Vec::new();
        let chunks = (ocz - cr..=ocz + cr).flat_map(|cz| (ocx - cr..=ocx + cr).map(move |cx| (cx, cz)));
        for (nth, (cx, cz)) in chunks.enumerate() {
            let side = |o: i32, c: i32| (c * 16 - o).max(o - (c * 16 + 15)).max(0) as i64;
            let least = side(origin[0], cx).pow(2) + side(origin[2], cz).pow(2);
            if least > best.far {
                continue;
            }
            if self.mobs.poi.is_loaded(cx, cz) {
                self.mobs.poi.in_chunk(cx, cz).for_each(|r| best.look(nth, r));
            } else if let Some(list) = self.world.with_loaded_chunk(ChunkPos { x: cx, z: cz }, |c| poi::built_in(c, cx, cz)) {
                list.iter().for_each(|r| best.look(nth, r));
            } else {
                far.push((least, nth, (cx, cz)));
            }
        }
        far.sort_unstable();
        let (world, read_pois) = (self.world.clone(), self.mob_store().poi_reader());
        move || {
            for some in far.chunks(64) {
                let mut some: Vec<_> = some.iter().take_while(|f| f.0 <= best.far).collect();
                if some.is_empty() {
                    break;
                }
                // (Those that are half made are not on the disk.)
                let mut half = Vec::new();
                for &&(least, nth, (x, z)) in &some {
                    if least <= best.far
                        && let Some(list) = world.with_begun_chunk(ChunkPos { x, z }, |c| poi::built_in(c, x, z))
                    {
                        half.push((x, z));
                        list.iter().for_each(|r| best.look(nth, r));
                    }
                }
                some.retain(|f| f.0 <= best.far && !half.contains(&f.2));
                for (at, saved) in read_pois(some.iter().map(|f| f.2).collect()) {
                    let nth = some.iter().find(|f| f.2 == at).map_or(0, |f| f.1);
                    poi::saved_in(&saved, at.0, at.1).iter().for_each(|r| best.look(nth, r));
                }
            }
            best.found
        }
    }

    /// The points of interest up to so far from a place, in what is loaded, the nearest first.
    pub(in crate::game::sim) fn points_near(&self, wanted: &[Kind], origin: [i32; 3], radius: i32) -> Vec<Record> {
        let far = |r: &Record| (0..3).map(|i| ((r.pos[i] - origin[i]) as i64).pow(2)).sum::<i64>();
        let fits = |r: &Record| wanted.contains(&r.kind) && far(r) <= (radius as i64).pow(2);
        let side = |i: usize| origin[i] - radius >> 4..=origin[i] + radius >> 4;
        let mut found = Vec::new();
        for (cz, cx) in side(2).flat_map(|cz| side(0).map(move |cx| (cz, cx))) {
            if self.mobs.poi.is_loaded(cx, cz) {
                found.extend(self.mobs.poi.in_chunk(cx, cz).filter(|r| fits(r)).copied());
            } else if let Some(list) = self.world.with_loaded_chunk(ChunkPos { x: cx, z: cz }, |c| poi::built_in(c, cx, cz)) {
                found.extend(list.into_iter().filter(fits));
            }
        }
        found.sort_by_key(far);
        found
    }
}

/// The nearest point of interest so far: how far (squared), in which chunk of those looked at, and what.
struct Nearest {
    wanted: Vec<Kind>,
    origin: [i32; 3],
    far: i64,
    nth: usize,
    found: Option<([i32; 3], Kind)>,
}

impl Nearest {
    fn look(&mut self, nth: usize, r: &Record) {
        let far: i64 = (0..3).map(|i| ((r.pos[i] - self.origin[i]) as i64).pow(2)).sum();
        if self.wanted.contains(&r.kind) && (far < self.far || far == self.far && nth < self.nth) {
            (self.far, self.nth, self.found) = (far, nth, Some((r.pos, r.kind)));
        }
    }
}
