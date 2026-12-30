//! Many blocks of a chunk section changed at once, for whoever changes thousands of them
//! (plugins' `set-blocks`): the section is written anew instead of block after block.

use super::chunk::{BLOCK_MIN_BITS, hm_test};
use super::worldgen::layers::Values;
use super::{ChunkPos, World, light_differs, min_y};
use crate::data::blocks::{flag, registry};
use crate::game::mob::blocks::path_type;

/// In place of a block: what is there stays.
pub const KEEP: u16 = u16::MAX;

/// What came of it. A place is `y << 8 | z << 4 | x` in the section.
#[derive(Default)]
pub struct Changed {
    /// The places that changed, with the block each had before.
    pub was: Vec<(u16, u16)>,
    /// The places that are as they were, for more than a block has to change there.
    pub left: Vec<u16>,
}

impl World {
    /// The blocks from `lo` to `hi`, x fastest, then z, then y. `KEEP` stands where no chunk is
    /// loaded: none is for this.
    pub fn read_box(&self, lo: [i32; 3], hi: [i32; 3], out: &mut [u16]) {
        let (wide, deep) = ((hi[0] - lo[0] + 1) as usize, (hi[2] - lo[2] + 1) as usize);
        let (low, high) = (self.dim.min_y(), self.dim.max_y());
        for cz in lo[2] >> 4..=hi[2] >> 4 {
            for cx in lo[0] >> 4..=hi[0] >> 4 {
                let (x0, x1) = (lo[0].max(cx * 16), hi[0].min(cx * 16 + 15));
                let (z0, z1) = (lo[2].max(cz * 16), hi[2].min(cz * 16 + 15));
                let live = self.loaded(ChunkPos { x: cx, z: cz });
                let chunk = live.as_ref().map(|l| l.chunk.read());
                let many = (x1 - x0 + 1) as usize;
                let row = |y: i32, z: i32| ((y - lo[1]) as usize * deep + (z - lo[2]) as usize) * wide + (x0 - lo[0]) as usize;
                for sy in lo[1] >> 4..=hi[1] >> 4 {
                    let layers = lo[1].max(sy * 16)..=hi[1].min(sy * 16 + 15);
                    // (Beyond the world is air.)
                    let inside = (low..high).contains(&(sy * 16));
                    let Some(c) = chunk.as_ref().filter(|_| inside) else {
                        let what = if inside { KEEP } else { crate::data::generated::AIR };
                        layers.for_each(|y| (z0..=z1).for_each(|z| out[row(y, z)..][..many].fill(what)));
                        continue;
                    };
                    let blocks = &c.sections[(sy * 16 - min_y()) as usize >> 4].blocks;
                    if let Some((rows, palette)) = blocks.plain_rows() {
                        // (As most sections are that somebody has just changed. Many rows are all air.)
                        for y in layers {
                            for z in z0..=z1 {
                                let mut kinds = rows[(y as usize & 15) << 4 | z as usize & 15] >> ((x0 & 15) * 4);
                                let out = &mut out[row(y, z)..][..many];
                                if kinds << ((16 - many) * 4) == 0 {
                                    out.fill(palette[0]);
                                    continue;
                                }
                                for o in out {
                                    *o = palette[kinds as usize & 15];
                                    kinds >>= 4;
                                }
                            }
                        }
                        continue;
                    }
                    for y in layers {
                        let (mut room, mut one) = ([0; 320], 0);
                        let (layer, palette) = blocks.layer(y as usize & 15, &mut room, &mut one);
                        for z in z0..=z1 {
                            let from = &layer[(z as usize & 15) << 4 | x0 as usize & 15..][..many];
                            out[row(y, z)..][..many].iter_mut().zip(from).for_each(|(o, &i)| *o = palette[i as usize]);
                        }
                    }
                }
            }
        }
    }

    /// Read places of a section (all by three numbers of their chunk section in the world), with
    /// one look at the chunk. A place is `x << 8 | z << 4 | y`.
    pub fn read_places<'a>(&self, [x, sy, z]: [i32; 3], places: impl Iterator<Item = (u16, &'a mut u16)>) {
        let live = self.live(ChunkPos { x, z });
        let c = live.chunk.read();
        let bottom = sy * 16 - min_y();
        for (at, out) in places {
            *out = c.get(at as i32 >> 8, bottom + (at as i32 & 15), at as i32 >> 4 & 15);
        }
    }

    /// Put `new` into section `sy` (block height / 16) of a loaded chunk. Only plain blocks go in
    /// this way, in the place of plain ones: those nothing else in the world knows of (`plain`
    /// has every state). Who calls sees to the others, and to the clients. Nobody around hears
    /// of it, but light and mobs' paths follow.
    pub fn set_section(&self, pos: ChunkPos, sy: i32, new: &[u16; 4096], plain: &[bool]) -> Changed {
        let mut out = Changed::default();
        let bottom = sy * 16 - min_y();
        if self.debug || !self.dim.contains_y(sy * 16) || new.iter().all(|&s| s == KEEP) {
            return out;
        }
        debug_assert!(!World::searching(), "a search changes blocks");
        let r = registry();
        let is_plain = |s: u16| plain.get(s as usize) == Some(&true);
        let live = self.live(pos);
        let section = bottom as usize >> 4;

        // Find out what changes, on what is there.
        let mut states = [0u16; 4096];
        {
            let c = live.chunk.read();
            let s = &c.sections[section];
            match s.blocks.compact() {
                (pal, None) => states.fill(pal[0]),
                (pal, Some(idx)) => states.iter_mut().zip(&idx).for_each(|(s, &i)| *s = pal[i as usize]),
            }
            // (Vanilla keeps no cave air where a whole section has nothing in it.)
            let nothing = s.is_empty() && !new.iter().any(|&n| (n as usize) < r.state_count() && !r.info(n).has(flag::AIR));
            for (i, (&n, cur)) in new.iter().zip(&mut states).enumerate() {
                if n == KEEP || n == *cur || n as usize >= r.state_count() || nothing {
                    continue;
                }
                if is_plain(n) && is_plain(*cur) {
                    out.was.push((i as u16, *cur));
                    *cur = n;
                } else {
                    out.left.push(i as u16);
                }
            }
        }
        if out.was.is_empty() {
            return out;
        }

        let mut g = live.chunk.write();
        let c = std::sync::Arc::make_mut(&mut *g);
        let s = &mut c.sections[section];
        s.blocks = super::pipeline::pack_section(Values::Each(&states), |v| v, BLOCK_MIN_BITS);
        s.recount();
        // The columns with changes: how high they are now.
        let mut columns = [false; 256];
        out.was.iter().for_each(|&(i, _)| columns[i as usize & 255] = true);
        for col in (0..256).filter(|&c| columns[c]) {
            for kind in 0..4 {
                let h = c.heightmaps.get(kind, col) as i32;
                if h > bottom + 16 {
                    continue;
                }
                let here = (0..16).rev().find(|&y| hm_test(kind, states[y << 8 | col])).map(|y| bottom + y as i32 + 1);
                let height = match here {
                    Some(top) => top as u16,
                    None if h > bottom => {
                        let (x, z) = (col as i32 & 15, col as i32 >> 4);
                        (0..bottom).rev().find(|&y| hm_test(kind, c.get(x, y, z))).map_or(0, |y| y + 1) as u16
                    }
                    None => h as u16,
                };
                c.heightmaps.plain()[kind][col] = height;
            }
        }
        live.odds_unknown();
        let (x0, z0) = (pos.x * 16, pos.z * 16);
        let place = |i: u16| (i as i32 & 15, i as i32 >> 8, i as i32 >> 4 & 15);
        let dark = out.was.iter().filter(|&&(i, old)| light_differs(old, states[i as usize]));
        let tracks = self.at(pos);
        tracks.due.add_many(
            pos,
            dark.map(|&(i, old)| {
                let (x, y, z) = place(i);
                ((x, bottom + y + 16, z), old)
            }),
        );
        drop(g);
        if self.buries() {
            use super::buried::rock;
            let gone = out.was.iter().filter(|&&(i, old)| rock(old) && !rock(states[i as usize]));
            tracks.opened.add(gone.map(|&(i, _)| {
                let (x, y, z) = place(i);
                [x0 + x, sy * 16 + y, z0 + z]
            }));
        }
        self.have_changed(&tracks, out.was.iter().map(|&(i, _)| {
            let (x, y, z) = place(i);
            [x0 + x, sy * 16 + y, z0 + z]
        }));
        self.changed(&live);
        tracks.touch(pos, &live);
        self.changes.mark(pos);
        if self.follow.any() {
            for &(i, old) in &out.was {
                let (x, y, z) = place(i);
                self.follow.changed(|| self.area().unwrap_or(0), [x0 + x, sy * 16 + y, z0 + z], old, states[i as usize]);
            }
        }
        // What is around those that are something else to walk on.
        let (mut lo, mut hi) = ([i32::MAX; 3], [i32::MIN; 3]);
        for &(i, old) in &out.was {
            if path_type(old) != path_type(states[i as usize]) {
                let (x, y, z) = place(i);
                for (a, v) in [x, y, z].into_iter().enumerate() {
                    (lo[a], hi[a]) = (lo[a].min(v - 1), hi[a].max(v + 1));
                }
            }
        }
        if lo[0] <= hi[0] {
            let from = [x0, sy * 16, z0];
            let [x, y, z] = std::array::from_fn(|a| [from[a] + lo[a], from[a] + hi[a]]);
            self.forget_walks(x, y, z);
        }
        out
    }
}
