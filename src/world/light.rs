//! Block light and sky light.
//!
//! Classic flood-fill engine: light moves to the six neighbours losing `max(1, opacity)`
//! per step; sky light additionally travels straight down at full strength through
//! columns of fully transparent blocks. Changes are applied incrementally with a
//! removal pass followed by a re-propagation pass, so a block edit touches only the cells
//! whose light actually changes. Coordinates here use `ly`, the y offset from the bottom
//! of the light range (one section below the world), so `ly` 16 is the world's floor.

use super::chunk::{Chunk, LIGHT_SECTIONS, Light};
use crate::data::blocks::{flag, registry};
use crate::data::generated as ids;
use std::collections::VecDeque;

pub const LY_MAX: i32 = (LIGHT_SECTIONS * 16) as i32;
const WORLD_LY: std::ops::Range<i32> = 16..16 + super::HEIGHT;

/// Light-level storage the engine works on (one chunk, or a 3x3 area of the world).
pub trait LightView {
    /// Block at absolute x/z; `None` if that chunk is not available.
    fn block(&self, x: i32, ly: i32, z: i32) -> Option<u16>;
    fn light(&self, sky: bool, x: i32, ly: i32, z: i32) -> u8;
    fn set_light(&mut self, sky: bool, x: i32, ly: i32, z: i32, v: u8);
    /// First `ly` above which the column is known to be all air.
    fn column_top(&self, _x: i32, _z: i32) -> i32 {
        LY_MAX
    }
    /// Whether the dimension has sky light (the Nether has none: it stays 0).
    fn has_sky(&self) -> bool {
        true
    }
}

#[inline]
pub fn opacity(s: u16) -> u8 {
    registry().info(s).dampening
}
#[inline]
pub fn emission(s: u16) -> u8 {
    registry().info(s).emission
}
#[inline]
fn passes_sky(s: u16) -> bool {
    let i = registry().info(s);
    i.dampening == 0 && (i.has(flag::AIR) || i.has(flag::SKYLIGHT_DOWN))
}

/// Lowest `ly` that receives undiminished sky light.
pub fn sky_source<V: LightView + ?Sized>(v: &V, x: i32, z: i32) -> i32 {
    let mut ly = v.column_top(x, z).min(LY_MAX);
    while ly > 0 {
        match v.block(x, ly - 1, z) {
            Some(s) if passes_sky(s) => ly -= 1,
            _ => break,
        }
    }
    ly
}

const DIRS: [(i32, i32, i32); 6] = [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)];

fn propagate<V: LightView + ?Sized>(v: &mut V, sky: bool, q: &mut VecDeque<(i32, i32, i32)>) {
    while let Some((x, y, z)) = q.pop_front() {
        let lvl = v.light(sky, x, y, z);
        if lvl <= 1 {
            continue;
        }
        for (dx, dy, dz) in DIRS {
            let (nx, ny, nz) = (x + dx, y + dy, z + dz);
            if !(0..LY_MAX).contains(&ny) {
                continue;
            }
            let Some(s) = v.block(nx, ny, nz) else { continue };
            let nl = lvl.saturating_sub(opacity(s).max(1));
            if nl > v.light(sky, nx, ny, nz) {
                v.set_light(sky, nx, ny, nz, nl);
                q.push_back((nx, ny, nz));
            }
        }
    }
}

fn remove<V: LightView + ?Sized>(v: &mut V, sky: bool, rem: &mut VecDeque<(i32, i32, i32, u8)>, prop: &mut VecDeque<(i32, i32, i32)>) {
    while let Some((x, y, z, lvl)) = rem.pop_front() {
        for (dx, dy, dz) in DIRS {
            let (nx, ny, nz) = (x + dx, y + dy, z + dz);
            if !(0..LY_MAX).contains(&ny) {
                continue;
            }
            let Some(s) = v.block(nx, ny, nz) else { continue };
            let nl = v.light(sky, nx, ny, nz);
            if nl == 0 {
                continue;
            }
            if nl < lvl {
                v.set_light(sky, nx, ny, nz, 0);
                rem.push_back((nx, ny, nz, nl));
                if !sky {
                    let e = emission(s);
                    if e > 0 {
                        v.set_light(false, nx, ny, nz, e);
                        prop.push_back((nx, ny, nz));
                    }
                }
            } else {
                prop.push_back((nx, ny, nz));
            }
        }
    }
}

/// Update light after the block at (x, ly, z) changed. `old_src`/`new_src` are the
/// column's sky sources before and after the change.
pub fn on_block_changed<V: LightView + ?Sized>(v: &mut V, x: i32, ly: i32, z: i32, old_src: i32, new_src: i32) {
    let Some(state) = v.block(x, ly, z) else { return };
    let mut rem = VecDeque::new();
    let mut prop = VecDeque::new();

    // Block light.
    let old = v.light(false, x, ly, z);
    if old > 0 {
        v.set_light(false, x, ly, z, 0);
        rem.push_back((x, ly, z, old));
    }
    remove(v, false, &mut rem, &mut prop);
    let e = emission(state);
    if e > v.light(false, x, ly, z) {
        v.set_light(false, x, ly, z, e);
    }
    prop.push_back((x, ly, z));
    for (dx, dy, dz) in DIRS {
        if (0..LY_MAX).contains(&(ly + dy)) && v.light(false, x + dx, ly + dy, z + dz) > 1 {
            prop.push_back((x + dx, ly + dy, z + dz));
        }
    }
    propagate(v, false, &mut prop);
    if !v.has_sky() {
        return;
    }

    // Sky light: cells that lost direct sky, then the changed cell itself.
    for y in old_src..new_src {
        let l = v.light(true, x, y, z);
        if l > 0 {
            v.set_light(true, x, y, z, 0);
            rem.push_back((x, y, z, l));
        }
    }
    let old = v.light(true, x, ly, z);
    if old > 0 {
        v.set_light(true, x, ly, z, 0);
        rem.push_back((x, ly, z, old));
    }
    remove(v, true, &mut rem, &mut prop);
    for y in new_src..old_src.max(new_src) {
        v.set_light(true, x, y, z, 15);
        prop.push_back((x, y, z));
    }
    if ly >= new_src {
        v.set_light(true, x, ly, z, 15);
    }
    prop.push_back((x, ly, z));
    for (dx, dy, dz) in DIRS {
        if (0..LY_MAX).contains(&(ly + dy)) && v.light(true, x + dx, ly + dy, z + dz) > 1 {
            prop.push_back((x + dx, ly + dy, z + dz));
        }
    }
    propagate(v, true, &mut prop);
}

// ---------------------------------------------------------------- single chunk

impl LightView for Chunk {
    fn block(&self, x: i32, ly: i32, z: i32) -> Option<u16> {
        if !(0..16).contains(&x) || !(0..16).contains(&z) {
            return None;
        }
        if !WORLD_LY.contains(&ly) {
            return Some(ids::AIR);
        }
        Some(self.get(x, ly - 16, z))
    }
    fn light(&self, sky: bool, x: i32, ly: i32, z: i32) -> u8 {
        if !(0..16).contains(&x) || !(0..16).contains(&z) {
            return 0;
        }
        let l = if sky { &self.sky } else { &self.block_light };
        l[(ly >> 4) as usize].get((((ly & 15) << 8) | (z << 4) | x) as usize)
    }
    fn set_light(&mut self, sky: bool, x: i32, ly: i32, z: i32, v: u8) {
        let l = if sky { &mut self.sky } else { &mut self.block_light };
        l[(ly >> 4) as usize].set((((ly & 15) << 8) | (z << 4) | x) as usize, v);
    }
    fn column_top(&self, _x: i32, _z: i32) -> i32 {
        self.highest_non_empty_section().map(|s| (s as i32 + 2) * 16).unwrap_or(16)
    }
    fn has_sky(&self) -> bool {
        self.dim.has_skylight()
    }
}

/// Compute all light of a chunk from scratch, ignoring its neighbours.
pub fn relight_chunk_standalone(c: &mut Chunk) {
    let top = c.highest_non_empty_section().map(|s| (s as i32 + 2) * 16).unwrap_or(16);
    let sky = c.dim.has_skylight();
    for li in 0..LIGHT_SECTIONS {
        c.sky[li] = Light::Uniform(if sky && li as i32 * 16 >= top { 15 } else { 0 });
        c.block_light[li] = Light::Uniform(0);
    }
    let v = c;
    let mut q = VecDeque::new();
    if sky {
        sky_light_standalone(v, top, &mut q);
    }
    block_light_standalone(v, &mut q);
}

fn sky_light_standalone(v: &mut Chunk, top: i32, q: &mut VecDeque<(i32, i32, i32)>) {
    let mut src = [0i32; 256];
    for z in 0..16 {
        for x in 0..16 {
            let s = sky_source(&*v, x, z);
            src[(z * 16 + x) as usize] = s;
            for y in s..top {
                v.set_light(true, x, y, z, 15);
            }
        }
    }
    for z in 0..16i32 {
        for x in 0..16i32 {
            let s = src[(z * 16 + x) as usize];
            let mut hi = s;
            for (dx, _, dz) in DIRS {
                let (nx, nz) = (x + dx, z + dz);
                if (0..16).contains(&nx) && (0..16).contains(&nz) {
                    hi = hi.max(src[(nz * 16 + nx) as usize]);
                }
            }
            for y in s..=hi.min(LY_MAX - 1) {
                q.push_back((x, y, z));
            }
        }
    }
    propagate(&mut *v, true, q);
}

fn block_light_standalone(v: &mut Chunk, q: &mut VecDeque<(i32, i32, i32)>) {
    let r = registry();
    for si in 0..super::chunk::SECTIONS {
        let (pal, _) = v.sections[si].blocks.compact();
        if pal.iter().all(|&s| r.info(s).emission == 0) {
            continue;
        }
        for i in 0..4096i32 {
            let (x, y, z) = (i & 15, i >> 8, (i >> 4) & 15);
            let e = emission(v.sections[si].blocks.get(i as usize));
            if e > 0 {
                let ly = (si as i32 + 1) * 16 + y;
                v.set_light(false, x, ly, z, e);
                q.push_back((x, ly, z));
            }
        }
    }
    propagate(&mut *v, false, q);
    for l in v.sky.iter_mut().chain(v.block_light.iter_mut()) {
        l.normalize();
    }
}

/// Finish the light of the centre chunk of a 3x3 area whose chunks each hold their
/// standalone light (`relight_chunk_standalone`): light flows across every border inside
/// the area. Light only travels 15 blocks, so the centre ends up exactly as if the whole
/// world had been lit; the neighbours only gain light, never more than their true value.
pub fn relight_borders<V: LightView + ?Sized>(v: &mut V, cx: i32, cz: i32) {
    let (x0, z0) = ((cx - 1) * 16, (cz - 1) * 16);
    for sky in [true, false] {
        if sky && !v.has_sky() {
            continue;
        }
        let mut q = VecDeque::new();
        for b in [16, 32] {
            for t in 0..48 {
                // Each pair of columns facing each other across a border. Above both
                // columns' tops everything is open sky on both sides, so nothing changes.
                for (ax, az, bx, bz) in [(x0 + b - 1, z0 + t, x0 + b, z0 + t), (x0 + t, z0 + b - 1, x0 + t, z0 + b)] {
                    let top = if sky { v.column_top(ax, az).max(v.column_top(bx, bz)).min(LY_MAX) } else { LY_MAX };
                    for ly in 0..top {
                        for (x, z) in [(ax, az), (bx, bz)] {
                            if v.light(sky, x, ly, z) > 1 {
                                q.push_back((x, ly, z));
                            }
                        }
                    }
                }
            }
        }
        propagate(v, sky, &mut q);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::chunk::flat_template;

    fn edit(c: &mut Chunk, x: i32, ly: i32, z: i32, s: u16) {
        let old = sky_source(c, x, z);
        c.set(x, ly - 16, z, s);
        let new = sky_source(c, x, z);
        on_block_changed(c, x, ly, z, old, new);
    }

    #[test]
    fn incremental_matches_full_relight() {
        let r = registry();
        let torch = r.state("torch", |_| None).unwrap();
        let mut c = flat_template();
        // Roof over a room, a torch inside, then knock a hole in the roof.
        for x in 2..12 {
            for z in 2..12 {
                edit(&mut c, x, 26, z, ids::STONE);
            }
        }
        edit(&mut c, 6, 20, 6, torch);
        edit(&mut c, 7, 26, 7, ids::AIR);
        edit(&mut c, 3, 26, 3, ids::AIR);
        edit(&mut c, 3, 26, 3, ids::STONE);
        let mut full = c.clone();
        relight_chunk_standalone(&mut full);
        for li in 0..LIGHT_SECTIONS {
            for i in 0..4096 {
                assert_eq!(c.sky[li].get(i), full.sky[li].get(i), "sky li {li} i {i}");
                assert_eq!(c.block_light[li].get(i), full.block_light[li].get(i), "block li {li} i {i}");
            }
        }
        assert_eq!(c.block_light[1].get((4 << 8) | (6 << 4) | 6), 14);
        assert_eq!(c.sky[1].get((5 << 8) | (2 << 4) | 4), 14); // one step in from open sky
        assert_eq!(c.sky[1].get((5 << 8) | (5 << 4) | 5), 11); // 4 steps from the sky shaft at 7,7
    }
}
