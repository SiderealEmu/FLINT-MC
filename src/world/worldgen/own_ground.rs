//! What the game does to the ground of land that a plugin made (`own`): it digs its caves through
//! it, and makes room and firm ground for its structures.
//!
//! The noise of the game's caves asks how deep below the open a block is, and where the surface is.
//! For the game's own land the noise that makes the land answers that (`overworld/sloped_cheese`,
//! `overworld/preliminary_surface_level`). Here two functions stand in for them which look at what
//! the plugin made (`df::OfLand`, `Around`); the rest is the game's: the same caves with the same
//! water and lava in them.

use super::aquifer::{AIR, ASK, Aquifer, SOLID};
use super::cells::Density;
use super::df::{Df, Loader, OfLand};
use super::edges::Edges;
use super::feature::level::{has_block_entity, in_tag, liquid, tag};
use super::own::Own;
use super::router;
use super::sampler::{Ctx, FieldSampler, KnowsLand};
use super::terrain::{Generator, Proto};
use super::volume::Volume;
use crate::data::blocks::registry;
use crate::world::chunk::motion_blocking;
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::sync::Arc;

/// What the game's own noise settings call how deep below the open a block is.
const DEPTHS: [&str; 3] = ["overworld/sloped_cheese", "overworld_amplified/sloped_cheese", "overworld_large_biomes/sloped_cheese"];
/// And how high the ground is.
const SURFACES: [&str; 3] =
    ["overworld/preliminary_surface_level", "overworld_amplified/preliminary_surface_level", "overworld_large_biomes/preliminary_surface_level"];
/// From here up the noise of the caves only knows air: there is no land of the game's so high.
const NO_LAND: i32 = 240;
/// The corners at which that noise looks at the land are so far apart (`Df::Upscale`).
const WIDE: usize = 4;
const TALL: usize = 8;
/// More blocks than this above a block are all the same.
const DEEP: u8 = 32;
/// So many blocks into the ground, or above it, its density (`density`) is as large or as small as it gets.
const FAR: usize = 21;
/// How many layers of ground a structure's surroundings get anew when it is raised or cut.
const SKIN: usize = 4;

/// Have the noise ask the land, and not the noise the game's own land is made of.
pub fn stand_in(loader: &mut Loader) {
    DEPTHS.iter().for_each(|id| loader.stand_in(id, Df::Land(OfLand::Depth)));
    SURFACES.iter().for_each(|id| loader.stand_in(id, Df::Land(OfLand::Surface)));
}

/// Whether these noise settings have caves in their noise that ask for the land.
pub fn asked(loader: &Loader) -> bool {
    DEPTHS.iter().any(|id| loader.refers_to(id))
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Open,
    Liquid,
    Ground,
}

/// What a block is to caves and structures. Trees are no ground, as there are none yet when the
/// game's own land gets its structures.
fn kind(state: u16) -> Kind {
    if liquid(state) {
        Kind::Liquid
    } else if motion_blocking(state) && !in_tag(state, tag("logs")) && !in_tag(state, tag("leaves")) {
        Kind::Ground
    } else {
        Kind::Open
    }
}

/// `kind`, which remembers what it was asked: land is made of a few blocks, and to find out about one takes a while.
struct Kinds([(u16, Kind); 64]);

impl Kinds {
    fn new() -> Kinds {
        Kinds([(AIR, Kind::Open); 64])
    }

    #[inline]
    fn of(&mut self, state: u16) -> Kind {
        let known = &mut self.0[state as usize & 63];
        if state != known.0 {
            *known = (state, kind(state));
        }
        known.1
    }
}

/// How many layers there are up to the highest that is not all air (or the last, which may not be whole).
pub(super) fn used_layers(blocks: &[u16]) -> usize {
    // (All at once, not up to the first: that way many are looked at side by side.)
    let used = |layer: &[u16]| layer.iter().fold(0, |any, b| any | (b ^ AIR)) != 0;
    blocks.chunks(256).rposition(used).map_or(0, |y| y + 1)
}

/// What caves and structures want to know of a chunk. It is kept for longer than its blocks.
pub struct Shape {
    /// The first layer free of ground and water, and the first free of ground, by column.
    heights: [[u16; 256]; 2],
    /// How many blocks of ground there are from a corner up to the open (`DEEP` at the most), by
    /// `(layer / TALL * 4 + z / WIDE) * 4 + x / WIDE`.
    deep: Vec<u8>,
}

impl Shape {
    pub fn of(blocks: &[u16], height: i32) -> Shape {
        let mut s = Shape { heights: [[0; 256]; 2], deep: vec![0; height as usize / TALL * 16] };
        let mut kinds = Kinds::new();
        let mut run = [0u8; 16];
        // In how many columns there is no ground so far.
        let mut open = 256;
        for (y, layer) in blocks[..(used_layers(blocks) * 256).min(blocks.len())].chunks(256).enumerate().rev() {
            if open > 0 {
                for (i, &b) in layer.iter().enumerate().filter(|(_, b)| **b != AIR) {
                    let k = kinds.of(b);
                    if k != Kind::Open && s.heights[0][i] == 0 {
                        s.heights[0][i] = y as u16 + 1;
                    }
                    if k == Kind::Ground && s.heights[1][i] == 0 {
                        s.heights[1][i] = y as u16 + 1;
                        open -= 1;
                    }
                }
            }
            for (c, run) in run.iter_mut().enumerate() {
                let i = (c / 4 * 16 + c % 4) * WIDE;
                *run = if layer.get(i).is_some_and(|&b| kinds.of(b) == Kind::Ground) { (*run + 1).min(DEEP) } else { 0 };
            }
            if y % TALL == 0 {
                s.deep[y / TALL * 16..][..16].copy_from_slice(&run);
            }
        }
        s
    }

    /// The first layer free in a column: of ground and water, or of ground.
    pub fn free_from(&self, x: i32, z: i32, water_too: bool) -> i32 {
        self.heights[!water_too as usize][((z & 15) * 16 + (x & 15)) as usize] as i32
    }
}

/// A column as `Generator::base_column` has it: `SOLID`, liquids and `AIR` up to the highest that is not.
pub fn column(blocks: &[u16]) -> Vec<u16> {
    let mut kinds = Kinds::new();
    let mut all: Vec<u16> = blocks
        .iter()
        .map(|&b| match kinds.of(b) {
            Kind::Ground => SOLID,
            Kind::Liquid => b,
            Kind::Open => AIR,
        })
        .collect();
    all.truncate(all.iter().rposition(|b| *b != AIR).map_or(0, |i| i + 1));
    all
}

/// The land round a chunk, for the noise of its caves.
struct Around<'a> {
    g: &'a Generator,
    own: &'a Own,
    shapes: RefCell<FxHashMap<(i32, i32), Option<Arc<Shape>>>>,
}

impl Around<'_> {
    fn ask<R>(&self, x: i32, z: i32, or: R, get: impl Fn(&Shape) -> R) -> R {
        let at = (x >> 4, z >> 4);
        let mut shapes = self.shapes.borrow_mut();
        let shape = shapes.entry(at).or_insert_with(|| self.own.shape(self.g, at.0, at.1));
        shape.as_deref().map_or(or, get)
    }
}

impl KnowsLand for Around<'_> {
    fn of_land(&self, what: OfLand, x: i32, y: i32, z: i32) -> f32 {
        let min_y = self.g.min_y;
        match what {
            // The noise takes less than 1.5625 for near the surface, where only a few caves have
            // their entrances, and has all of them from 2.35 on. It never hears of the open: that would
            // have it cut off slopes, and what is open is open anyway.
            OfLand::Depth => {
                let at = |s: &Shape| {
                    let layer = (y - min_y).max(0) as usize / TALL;
                    s.deep.get((layer * 4 + (z & 15) as usize / WIDE) * 4 + (x & 15) as usize / WIDE).copied().unwrap_or(0)
                };
                let deep = self.ask(x, z, 0, at) as f32;
                if deep < 10.0 { 1.25 + deep * 0.03125 } else { 1.5625 + (deep - 10.0) * 0.156 }
            }
            // (The game's is a little below the real one, and a multiple of 8.)
            OfLand::Surface => self.ask(x, z, self.g.settings.sea_level, |s| (min_y + s.free_from(x, z, false) - 4).div_euclid(8) * 8) as f32,
        }
    }
}

/// Whether a block is ground as it is found in nature, which caves go through, and which can be raised
/// and cut: stone, earth, sand, ores, and whole blocks of plugins' own. What else a plugin put into its
/// land (a road, a wall) stays as it is.
fn natural(state: u16) -> bool {
    const TAGS: [&str; 10] =
        ["sculk_replaceable", "sand", "coal_ores", "copper_ores", "iron_ores", "gold_ores", "redstone_ores", "lapis_ores", "diamond_ores", "emerald_ores"];
    const MORE: [&str; 9] =
        ["snow_block", "powder_snow", "packed_ice", "raw_iron_block", "raw_copper_block", "nether_gold_ore", "nether_quartz_ore", "magma_block", "obsidian"];
    let r = registry();
    if state == AIR || liquid(state) || has_block_entity(state) {
        return false;
    }
    if r.is_custom(state) {
        return crate::data::behavior::full_block_shape(state);
    }
    TAGS.iter().any(|t| in_tag(state, tag(t))) || MORE.contains(&r.block_of(state).name)
}

/// `natural`, which remembers the last answer.
struct Natural(u16, bool);

impl Natural {
    fn is(&mut self, state: u16) -> bool {
        if state != self.0 {
            *self = Natural(state, natural(state));
        }
        self.1
    }
}

/// How much of a density there is so many blocks into the ground (or, below 0, above it): about what
/// the game's own land has there.
fn density(blocks: i32) -> f32 {
    ((blocks as f32 - 0.5) * 0.05).clamp(-1.0, 1.0)
}

impl Generator {
    /// Raise the ground under structures and cut it where they need room (`Beardifier`), as the
    /// game's own land grows round them. `stone`: what it is raised with where the game gives the
    /// ground its look afterwards; otherwise the top layers there were lie on top again.
    pub(super) fn level_ground(&self, blocks: &mut [u16], beard: &dyn FieldSampler, cx: i32, cz: i32, stone: Option<u16>) {
        let Some((low, high)) = beard.reach() else { return };
        let (low, high) = ((low - self.min_y).max(0), (high - self.min_y).min(self.height - 1));
        if low > high {
            return;
        }
        let vol = Volume::blocks(16, high - low + 1, 16, cx << 4, self.min_y + low, cz << 4);
        let mut more = vec![0f32; vol.size()];
        beard.sample_volume(&mut more, &vol);
        let (low, height) = (low as usize, self.height as usize);
        let used = if stone.is_none() { used_layers(blocks) } else { 0 };
        let mut kinds = Kinds::new();
        let (mut nature, mut skins) = (Natural(AIR, false), Natural(AIR, false));
        let room = (vol.size_y as usize + 2 * FAR).min(height);
        let (mut column, mut new, mut ground, mut far) = (vec![AIR; room], vec![AIR; room], vec![false; room], vec![0i32; room]);
        for (x, z) in (0..256).map(|i| (i & 15, i >> 4)) {
            let own = &more[vol.index(x, 0, z)..][..vol.size_y as usize];
            let (Some(first), Some(last)) = (own.iter().position(|d| *d != 0.0), own.iter().rposition(|d| *d != 0.0)) else { continue };
            // The layers to look at: what lies `FAR` from a block no longer matters to it. Heights are counted from there on.
            let from = (low + first).saturating_sub(FAR);
            let tall = (low + last + 1 + FAR).min(height) - from;
            let (column, new, ground, far) = (&mut column[..tall], &mut new[..tall], &mut ground[..tall], &mut far[..tall]);
            let at = |y: usize| ((y + from) * 16 + z as usize) * 16 + x as usize;
            let mut known = (AIR, false);
            for (y, (b, g)) in column.iter_mut().zip(&mut *ground).enumerate() {
                *b = blocks[at(y)];
                if *b != known.0 {
                    known = (*b, kinds.of(*b) == Kind::Ground);
                }
                *g = known.1;
            }
            // How far each block is from the open above it, or from the ground below it.
            let mut run = 0;
            for (far, &g) in far.iter_mut().zip(&*ground).rev() {
                run = if g { run + 1 } else { 0 };
                *far = run;
            }
            let mut run = -(FAR as i32);
            for (far, &g) in far.iter_mut().zip(&*ground) {
                run = if g { 1 } else { run - 1 };
                if !g {
                    *far = run;
                }
            }
            // What is to be another block: ground where there was none, or none where there was some.
            let (first, last) = (first + low - from, last + low - from);
            let mut other = |y: usize| {
                let firm = density(far[y]) + own[y + from - low] > 0.0;
                firm != ground[y] && if firm { !has_block_entity(column[y]) } else { nature.is(column[y]) }
            };
            let Some(highest) = (first..=last).rev().find(|&y| other(y)) else { continue };
            // (Its top layers may lie anywhere above or below.)
            let top = (0..used).rev().find(|&y| kinds.of(blocks[y * 256 + (z * 16 + x) as usize]) == Kind::Ground);
            let mut skin = [AIR; SKIN];
            let mut thick = 0;
            if let Some(t) = top {
                for y in (0..=t).rev().take(SKIN) {
                    let b = blocks[y * 256 + (z * 16 + x) as usize];
                    if !skins.is(b) {
                        break;
                    }
                    skin[thick] = b;
                    thick += 1;
                }
            }
            let skin = &skin[..thick];
            let raw = stone.or(skin.last().copied()).unwrap_or_else(|| self.default_block());
            new.copy_from_slice(column);
            for y in (first..=highest).rev().filter(|&y| other(y)) {
                // (Water stands in what is dug at its bottom.)
                new[y] = if ground[y] { new.get(y + 1).copied().filter(|&b| liquid(b)).unwrap_or(AIR) } else { raw };
            }
            if stone.is_none() && !skin.is_empty() {
                let mut deep = 0;
                for y in (first.saturating_sub(SKIN)..tall.min(last + 2 + SKIN)).rev() {
                    deep = if kinds.of(new[y]) == Kind::Ground { deep + 1 } else { 0 };
                    if deep > 0 && nature.is(new[y]) {
                        let was_skin = top.is_some_and(|t| y + from <= t && y + from + skin.len() > t);
                        if let Some(&b) = skin.get(deep - 1) {
                            new[y] = b;
                        } else if was_skin {
                            new[y] = raw;
                        }
                    }
                }
            }
            // (Flowers and the like go with the ground they stood on.)
            let mut goes = |b: u16| b != AIR && kinds.of(b) == Kind::Open && !has_block_entity(b);
            for y in 1..tall {
                if new[y - 1] == AIR && column[y - 1] != AIR && new[y] == column[y] && goes(new[y]) {
                    new[y] = AIR;
                }
            }
            if new[tall - 1] == AIR && column[tall - 1] != AIR {
                for y in (tall..height - from).map(at) {
                    if !goes(blocks[y]) {
                        break;
                    }
                    blocks[y] = AIR;
                }
            }
            for (y, (new, old)) in new.iter().zip(&*column).enumerate() {
                if new != old {
                    blocks[at(y)] = *new;
                }
            }
        }
    }

    /// Dig the game's caves through a chunk of a plugin's land. `blocks`: what the plugin made. `edges`:
    /// the noise its neighbours left, which are given back with what this chunk adds.
    pub(super) fn dig_caves(&self, own: &Own, p: &mut Proto, blocks: &[u16], beard: Option<&dyn FieldSampler>, edges: Option<Box<Edges>>) -> Option<Box<Edges>> {
        let s = &self.settings;
        let base = ((s.min_y - self.min_y) * 256) as usize;
        let mut kinds = Kinds::new();
        let within = &blocks[base..base + (s.height * 256) as usize];
        let Some(top) = within[..used_layers(within) * 256].iter().rposition(|&b| kinds.of(b) == Kind::Ground).map(|i| i as i32 / 256) else { return edges };
        let vol = Volume::blocks(16, top + 1, 16, p.cx << 4, s.min_y, p.cz << 4);
        let around = Around { g: self, own, shapes: Default::default() };
        let mut ctx = Ctx::cached();
        ctx.beardifier = beard;
        ctx.land = Some(&around);
        ctx.edges = edges;
        let mut aquifer = Aquifer::new(&self.rs, &mut ctx, &vol, self.picker);
        // (Most of the ground has no cave far and wide, which the corners of the noise's cells tell.)
        let mut noise = own.noise_caves.then(|| Density::new(&self.rs.router[router::FINAL_DENSITY], &mut ctx, &vol, vol.size_y));
        // The game's own land ends at -64, where its caves close: so they do here.
        let shut = |y: i32| if s.min_y > -64 { (1.0 - y as f32 / 24.0).max(0.0) * 0.3 } else { 0.0 };
        let mask = self.carving_mask(&mut ctx, p.cx, p.cz);
        let uncarvable = tag("uncarvable");
        let dirt = crate::data::generated::DIRT;
        let mut nature = Natural(AIR, false);
        let there = |x: i32, y: i32, z: i32| {
            if (0..16).contains(&x) && (0..16).contains(&z) { within.get(((y * 16 + z) * 16 + x) as usize).copied().unwrap_or(AIR) } else { AIR }
        };
        for (x, z) in (0..256).map(|i| (i & 15, i >> 4)) {
            // What lay on top, where the top is gone.
            let mut lost = None;
            let from = noise.as_ref().map_or(0, |d| d.column(x, z));
            // The next places from here down where the noise has a cave, and where a tunnel goes through.
            let (mut next_open, mut next_carved) = (i32::MAX, i32::MAX);
            let mut from_here = top + 1;
            while from_here > 0 {
                let mut y = from_here - 1;
                // Most blocks: there is no cave, and nothing is left over from one above.
                if lost.is_none() {
                    if let Some(d) = noise.as_ref().filter(|_| next_open > y) {
                        let high = y.min(NO_LAND - 1 - s.min_y);
                        let run = if high < 0 { &[][..] } else { d.run(from, from + high as usize) };
                        next_open = run.iter().rposition(|d| !(*d > 0.0)).map_or(-1, |y| y as i32);
                    } else if noise.is_none() {
                        next_open = -1;
                    }
                    if next_carved > y {
                        next_carved = mask.as_ref().and_then(|m| m.highest_carved(x, s.min_y, vol.block_y(y), z)).map_or(-1, |by| by - s.min_y);
                    }
                    y = next_open.max(next_carved);
                    if y < 0 {
                        break;
                    }
                }
                from_here = y;
                let (bx, by, bz) = (vol.block_x(x), vol.block_y(y), vol.block_z(z));
                let carved = mask.as_ref().is_some_and(|m| m.is_carved(x, by, z));
                let at = from + y as usize;
                // (A density that is no number, which only a pack's can be, digs nothing.)
                let dug = by < NO_LAND && noise.as_ref().is_some_and(|d| !(d.at(at) > 0.0) && d.at(at) != f32::NEG_INFINITY);
                let i = p.idx(x, by, z);
                let old = p.blocks[i];
                if old == AIR {
                    continue;
                }
                if !nature.is(old) || in_tag(old, uncarvable) {
                    lost = None;
                    continue;
                }
                let mut left = SOLID;
                if let Some(n) = noise.as_mut().filter(|_| dug) {
                    let shut = shut(y);
                    let d = shut + if shut > 0.0 { n.ask(&mut ctx, at) } else { n.at(at) };
                    if !(d > 0.0) {
                        left = aquifer.compute_or_ask(&mut ctx, bx, by, bz, d as f64);
                        if left == ASK {
                            let d = n.ask(&mut ctx, at);
                            left = aquifer.compute(&mut ctx, bx, by, bz, d as f64);
                        }
                    }
                }
                if left == SOLID && carved {
                    left = aquifer.compute(&mut ctx, bx, by, bz, 0.0);
                }
                let above = there(x, y + 1, z);
                // Water of the plugin's own stays in its bed.
                if left == AIR {
                    let next = [above, there(x - 1, y, z), there(x + 1, y, z), there(x, y, z - 1), there(x, y, z + 1)];
                    if next.iter().any(|&b| b != AIR && kinds.of(b) == Kind::Liquid) {
                        left = SOLID;
                    }
                }
                if left == SOLID {
                    if old == dirt
                        && let Some(grass) = lost
                    {
                        p.blocks.set(i, grass);
                    }
                    lost = None;
                    continue;
                }
                p.blocks.set(i, left);
                if left != AIR && aquifer.should_schedule_fluid_update() {
                    p.post.push(i as u32);
                }
                if kinds.of(above) == Kind::Open {
                    lost = (left == AIR && in_tag(old, tag("grass_blocks"))).then_some(old);
                    // (Flowers and the like go with the ground they stood on.)
                    let over = i + 256;
                    if above != AIR && !has_block_entity(above) && over < (p.height * 256) as usize && p.blocks[over] == above {
                        p.blocks.set(over, AIR);
                    }
                } else if left != AIR {
                    lost = None;
                }
            }
        }
        // Water at the edge of the chunk flows if the next one has a cave there.
        for y in (s.sea_level - s.min_y).max(0)..=top {
            for i in 0..16 {
                for (x, z) in [(0, i), (15, i), (i, 0), (i, 15)] {
                    let b = there(x, y, z);
                    if b != AIR && kinds.of(b) == Kind::Liquid {
                        p.post.push(p.idx(x, vol.block_y(y), z) as u32);
                    }
                }
            }
        }
        if let Some(d) = noise {
            d.release(&mut ctx);
        }
        ctx.edges.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::generated as ids;
    use crate::world::dim::Dim;
    use crate::world::worldgen::own::{Land, MakesLand, Plan, Trouble, Wanted, set_maker};
    use crate::world::worldgen::structure::{Store, beard::Beardifier, registry as structures};
    use serde_json::{Value, json};
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Something a structure could ask for: here and there a stretch of a column that is to be ground, or open.
    struct Wishes(Vec<([i32; 2], [i32; 2], f32)>);

    impl FieldSampler for Wishes {
        fn sample_volume(&self, out: &mut [f32], vol: &Volume) {
            for (x, z, y) in (0..vol.size_x).flat_map(|x| (0..vol.size_z).flat_map(move |z| (0..vol.size_y).map(move |y| (x, z, y)))) {
                out[vol.index(x, y, z)] = self.sample_value(vol.block_x(x), vol.block_y(y), vol.block_z(z));
            }
        }
        fn sample_value(&self, x: i32, y: i32, z: i32) -> f32 {
            self.0.iter().filter(|(at, from, _)| (at[0] - x).abs() < 5 && (at[1] - z).abs() < 5 && (from[0]..=from[1]).contains(&y)).map(|w| w.2).sum()
        }
        fn max_y(&self) -> i32 {
            i32::MAX
        }
        fn reach(&self) -> Option<(i32, i32)> {
            Some((self.0.iter().map(|w| w.1[0]).min()?, self.0.iter().map(|w| w.1[1]).max()?))
        }
    }

    /// The same as the rule says it: each column from the bottom of the world to its top.
    fn plainly(g: &Generator, blocks: &mut [u16], beard: &dyn FieldSampler, cx: i32, cz: i32, stone: Option<u16>) {
        let vol = Volume::blocks(16, g.height, 16, cx << 4, g.min_y, cz << 4);
        let mut more = vec![0f32; vol.size()];
        beard.sample_volume(&mut more, &vol);
        let mut kinds = Kinds::new();
        let mut nature = Natural(AIR, false);
        for (x, z) in (0..256).map(|i| (i & 15, i >> 4)) {
            let own = &more[vol.index(x, 0, z)..][..g.height as usize];
            let (Some(low), Some(high)) = (own.iter().position(|d| *d != 0.0), own.iter().rposition(|d| *d != 0.0)) else { continue };
            let at = |y: usize| (y * 16 + z as usize) * 16 + x as usize;
            let column: Vec<u16> = (0..own.len()).map(|y| blocks[at(y)]).collect();
            let ground: Vec<bool> = column.iter().map(|&b| kinds.of(b) == Kind::Ground).collect();
            // How far each block is from the open above it, or from the ground below it.
            let mut far = vec![0i32; own.len()];
            for y in (0..own.len()).rev().filter(|&y| ground[y]) {
                far[y] = far.get(y + 1).map_or(1, |f| if ground[y + 1] { f + 1 } else { 1 });
            }
            for y in (0..own.len()).filter(|&y| !ground[y]) {
                far[y] = if y == 0 {
                    -(own.len() as i32)
                } else if ground[y - 1] {
                    0
                } else {
                    far[y - 1] - 1
                };
            }
            let top = ground.iter().rposition(|g| *g);
            let skin: Vec<u16> =
                top.map(|t| (0..SKIN).map_while(|k| t.checked_sub(k)).map(|y| column[y]).take_while(|b| nature.is(*b)).collect()).unwrap_or_default();
            let raw = stone.or(skin.last().copied()).unwrap_or_else(|| g.default_block());
            let mut new = column.clone();
            let mut changed = false;
            for y in (low..=high).rev() {
                let firm = density(far[y]) + own[y] > 0.0;
                if firm == ground[y] {
                    continue;
                }
                if firm && !has_block_entity(column[y]) {
                    new[y] = raw;
                } else if !firm && nature.is(column[y]) {
                    // (Water stands in what is dug at its bottom.)
                    new[y] = new.get(y + 1).copied().filter(|&b| liquid(b)).unwrap_or(AIR);
                } else {
                    continue;
                }
                changed = true;
            }
            if !changed {
                continue;
            }
            if stone.is_none() && !skin.is_empty() {
                let mut deep = 0;
                for y in (0..new.len().min(high + 2 + SKIN)).rev() {
                    deep = if kinds.of(new[y]) == Kind::Ground { deep + 1 } else { 0 };
                    if deep > 0 && y + SKIN >= low && nature.is(new[y]) {
                        let was_skin = top.is_some_and(|t| y <= t && y + skin.len() > t);
                        if let Some(&b) = skin.get(deep - 1) {
                            new[y] = b;
                        } else if was_skin {
                            new[y] = raw;
                        }
                    }
                }
            }
            // (Flowers and the like go with the ground they stood on.)
            for y in 1..new.len() {
                if new[y] != AIR
                    && new[y] == column[y]
                    && new[y - 1] == AIR
                    && column[y - 1] != AIR
                    && kinds.of(new[y]) == Kind::Open
                    && !has_block_entity(new[y])
                {
                    new[y] = AIR;
                }
            }
            (0..new.len()).for_each(|y| blocks[at(y)] = new[y]);
        }
    }

    /// Levelling looks only at what lies near what it changes, and comes to the same as looking at all of it.
    #[test]
    fn ground_is_levelled_by_the_rule() {
        let source = crate::world::worldgen::biome::Source::MultiNoise(crate::world::worldgen::biome::preset("overworld").unwrap());
        let g = Generator::new("overworld", source, 1, -64, 384).unwrap();
        let named = |n: &str| registry().state(n, |_| None).unwrap();
        let kinds = [ids::STONE, ids::DIRT, ids::GRASS_BLOCK, ids::WATER, AIR, AIR, named("short_grass"), named("sugar_cane"), named("oak_planks"), named("chest"), named("oak_leaves")];
        let mut r = fastrand::Rng::with_seed(9);
        let mut changed = 0;
        for round in 0..160 {
            // Columns of a few stretches each, and here and there a tall plant.
            let mut blocks = vec![AIR; 384 * 256];
            for i in 0..256 {
                let mut y = 0;
                while y < 384 && r.u32(0..12) > 0 {
                    let (b, n) = (kinds[r.usize(..kinds.len())], if r.bool() { r.usize(1..6) } else { r.usize(1..120) });
                    (y..(y + n).min(384)).for_each(|y| blocks[y * 256 + i] = b);
                    y += n;
                }
            }
            let wish = |r: &mut fastrand::Rng| {
                let y = if r.u32(0..6) == 0 { [-70, 300][r.usize(..2)] } else { r.i32(-64..200) };
                ([r.i32(0..16), r.i32(0..16)], [y, y + r.i32(0..40)], r.f32() * 3.0 - 1.5)
            };
            let wishes = Wishes((0..r.usize(0..5)).map(|_| wish(&mut r)).collect());
            let stone = (round % 2 == 0).then_some(ids::STONE);
            let (mut new, mut plain) = (blocks.clone(), blocks.clone());
            g.level_ground(&mut new, &wishes, 0, 0, stone);
            plainly(&g, &mut plain, &wishes, 0, 0, stone);
            if let Some(i) = (0..new.len()).find(|&i| new[i] != plain[i]) {
                panic!("round {round}: {} instead of {} at layer {} of column {}, {:?}", new[i], plain[i], i / 256, i % 256, wishes.0);
            }
            changed += new.iter().zip(&blocks).filter(|(a, b)| a != b).count();
        }
        assert!(changed > 20_000, "{changed} blocks changed");
    }

    /// Hills of stone up to y 64 to 96, and a sea up to y 63 in the west.
    struct Hills {
        dressed: bool,
        asked: AtomicU32,
    }

    fn high(x: i32, z: i32) -> i32 {
        let hill = 80.0 + 16.0 * (x as f64 / 40.0).sin() * (z as f64 / 50.0).cos();
        if x < -200 { 44 } else { hill as i32 }
    }

    impl MakesLand for Hills {
        fn make(&self, w: &Wanted) -> Result<Land, Trouble> {
            self.asked.fetch_add(1, Ordering::Relaxed);
            let mut blocks = vec![AIR; 256 * 176];
            for (i, b) in blocks.iter_mut().enumerate() {
                let (x, z, y) = ((w.x << 4) + (i as i32 & 15), (w.z << 4) + (i as i32 >> 4 & 15), i as i32 / 256 + w.min_y);
                let top = high(x, z);
                *b = match y {
                    y if y == w.min_y => registry().state("bedrock", |_| None).unwrap(),
                    y if y < top - 4 || self.dressed && y < top => ids::STONE,
                    y if y < top - 1 => ids::DIRT,
                    y if y < top => ids::GRASS_BLOCK,
                    y if y < 63 => ids::WATER,
                    _ => AIR,
                };
            }
            Ok(Land { blocks, dressed: self.dressed, ..Land::default() })
        }
    }

    fn land(name: &str, dressed: bool, more: Value) -> (Generator, Arc<Hills>) {
        let who = Arc::new(Hills { dressed, asked: AtomicU32::new(0) });
        set_maker(name, who.clone());
        let mut plan = json!({"plugin": name, "biomes": ["minecraft:plains"]});
        more.as_object().unwrap().iter().for_each(|(k, v)| plan[k] = v.clone());
        (Plan::parse(&plan).unwrap().generator(12345, Dim::Overworld).unwrap(), who)
    }

    /// What share of the ground so deep below the surface is open, from `from` to `to` blocks down.
    fn open(chunks: &[Proto], from: i32, to: i32, what: impl Fn(u16) -> bool) -> f64 {
        let (mut all, mut open) = (0, 0);
        for p in chunks {
            for (x, z) in (0..256).map(|i| (i & 15, i >> 4)) {
                let top = high(p.block_x(x), p.block_z(z));
                for y in (top - to).max(p.min_y + 1)..top - from {
                    all += 1;
                    open += what(p.get(x, y, z)) as u32;
                }
            }
        }
        open as f64 / all as f64
    }

    fn square(g: &Generator, cx: i32, cz: i32, side: i32) -> Vec<Proto> {
        (0..side * side).map(|i| g.generate(cx + i % side, cz + i / side)).collect()
    }

    #[test]
    fn caves_go_through_a_plugins_land() {
        let (g, who) = land("ground-caves", false, json!({"caves": true}));
        assert!(g.own.as_ref().unwrap().noise_caves);
        let all = square(&g, 4, 4, 8);
        // Every chunk is made once, those round them for what the caves ask.
        assert!(who.asked.load(Ordering::Relaxed) <= 18 * 18, "{}", who.asked.load(Ordering::Relaxed));
        let deep = open(&all, 16, 200, |b| b == AIR);
        assert!((0.03..0.4).contains(&deep), "{deep} is open");
        // Few of them reach the surface, and nothing cuts off the hills.
        let near = open(&all, 0, 1, |b| b == AIR);
        assert!(near < 0.06 && near < deep, "{near} is open at the surface, {deep} below");
        // There is water and lava in them, in the usual places.
        assert!(open(&all, 16, 200, |b| b == ids::WATER) > 0.002 && open(&all, 100, 200, |b| b == ids::LAVA) > 0.001);
        for p in &all {
            for i in 0..256 {
                assert_eq!(p.blocks[i], registry().state("bedrock", |_| None).unwrap(), "the bottom is whole");
            }
            // What was earth below grass that is gone is grass now.
            for (x, z) in (0..256).map(|i| (i & 15, i >> 4)) {
                let top = (0..p.height).rev().map(|y| p.get(x, y + p.min_y, z)).find(|&b| b != AIR).unwrap();
                assert!(top != ids::DIRT, "bare earth at {x} {z} of {} {}", p.cx, p.cz);
            }
        }
        // The same again, whoever is asked first.
        let (again, _) = land("ground-caves", false, json!({"caves": true}));
        for i in [63, 0, 27] {
            assert!(again.generate(all[i].cx, all[i].cz).blocks == all[i].blocks);
        }
        // Without them it is as the plugin made it.
        let (plain, _) = land("ground-caves", false, json!({}));
        assert_eq!(open(&square(&plain, 4, 4, 2), 0, 200, |b| b == AIR || b == ids::WATER), 0.0);
    }

    /// Caves go on in the next chunk where they end in one: as many blocks change from stone to open
    /// across the edges of chunks as anywhere else.
    #[test]
    fn caves_go_on_in_the_next_chunk() {
        let (g, _) = land("ground-edges", true, json!({"caves": true}));
        let all = square(&g, 0, 0, 6);
        let get = |x: i32, y: i32, z: i32| all[((z >> 4) * 6 + (x >> 4)) as usize].get(x & 15, y, z & 15) == AIR;
        let mut turns = [0u32; 16];
        for (x, z) in (0..95 * 96).map(|i| (i % 95, i / 95)) {
            for y in -60..60 {
                turns[(x & 15) as usize] += (get(x, y, z) != get(x + 1, y, z)) as u32;
                turns[(x & 15) as usize] += (get(z, y, x) != get(z, y, x + 1)) as u32;
            }
        }
        // (The last chunk's edge has none beyond it.)
        let edge = turns[15] as f64 * 6.0 / 5.0;
        let usual = turns[..15].iter().sum::<u32>() as f64 / 15.0;
        assert!(usual > 500.0 && edge < usual * 1.35, "{edge} at the edges, {usual} elsewhere: {turns:?}");
    }

    /// No cave under the sea or beside it takes its water in.
    #[test]
    fn the_sea_stays_where_it_is() {
        let (g, _) = land("ground-sea", false, json!({"caves": true}));
        let all = square(&g, -20, 0, 8);
        let mut wet = 0;
        for p in &all {
            for (x, z) in (1..15).flat_map(|x| (1..15).map(move |z| (x, z))) {
                for y in -50..63 {
                    if p.get(x, y, z) != ids::WATER {
                        continue;
                    }
                    wet += 1;
                    for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        let plugins = y >= 44 && p.block_x(x) < -200;
                        assert!(!plugins || p.get(x + a, y, z + b) != AIR, "water beside a cave at {} {y} {}", p.block_x(x), p.block_z(z));
                    }
                }
            }
        }
        assert!(wet > 10_000);
        // Without a sea there is none in the caves either.
        let (dry, _) = land("ground-sea", false, json!({"caves": true, "sea_level": -64}));
        assert!(open(&square(&dry, 4, 4, 4), 16, 60, |b| b == ids::WATER) < open(&square(&g, 4, 4, 4), 16, 60, |b| b == ids::WATER) + 0.01);
    }

    /// Villages stand on the hills, on ground made for them.
    #[test]
    fn villages_stand_on_a_plugins_land() {
        for dressed in [false, true] {
            let name = if dressed { "ground-village-d" } else { "ground-village" };
            let (g, _) = land(name, dressed, json!({"caves": true, "structures": ["minecraft:villages"]}));
            let store = Store::new();
            let state = g.structure_state();
            assert_eq!(state.possible.len(), 1);
            let near = (0..60 * 60).map(|i| (i % 60 + 20, i / 60 + 20)).find(|&(x, z)| state.is_structure_chunk(&g, state.possible[0], x, z)).unwrap();
            let start = store.starts(&g, near.0, near.1);
            assert_eq!(start.len(), 1);
            let (id, places) = {
                let s = start[0].lock().unwrap();
                (s.structure, s.pieces.iter().map(|p| *p.bb()).collect::<Vec<_>>())
            };
            assert!(structures().defs[id].full_id().contains("village"));
            assert!(places.len() > 20);
            // Houses begin where the ground is, not far above or below.
            let off = |b: &super::super::structure::bb::BoundingBox| (b.min_y - high((b.min_x + b.max_x) / 2, (b.min_z + b.max_z) / 2)).abs();
            let far = places.iter().filter(|b| off(b) > 9).count();
            assert!(far * 10 < places.len(), "{far} of {} are off the ground", places.len());
            // The ground under them is firm.
            let (mut firm, mut all) = (0, 0);
            for b in places.iter().filter(|b| b.max_x - b.min_x > 5 && b.max_z - b.min_z > 5).take(12) {
                let (x, z) = ((b.min_x + b.max_x) / 2, (b.min_z + b.max_z) / 2);
                let (cx, cz) = (x >> 4, z >> 4);
                let beard = Beardifier::for_chunk(&store.references(&g, cx, cz), cx, cz);
                let p = g.generate_shaped(cx, cz, beard.as_ref().map(|b| b as &dyn FieldSampler));
                all += 1;
                firm += (p.get(x & 15, b.min_y - 1, z & 15) != AIR) as i32;
                let top = p.get(x & 15, b.min_y, z & 15);
                assert!([AIR, ids::GRASS_BLOCK, ids::DIRT, ids::STONE].contains(&top), "{top}");
            }
            assert!(all > 4 && firm + 1 >= all, "{firm} of {all} stand on something");
        }
    }

    #[test]
    fn plans_with_caves_and_structures() {
        let parse = |j: Value| Plan::parse(&j).map(|p| (p.caves, p.structures.map(|s| s.len()), p.sea_level));
        assert_eq!(parse(json!({"plugin": "a"})), Ok((false, None, None)));
        assert_eq!(parse(json!({"plugin": "a", "caves": true, "structures": true, "sea_level": 40})), Ok((true, Some(0), Some(40))));
        assert_eq!(parse(json!({"plugin": "a", "structures": ["minecraft:villages"]})), Ok((false, Some(1), None)));
        assert!(parse(json!({"plugin": "a", "structures": 3})).is_err() && parse(json!({"plugin": "a", "sea_level": "high"})).is_err());
    }
}
