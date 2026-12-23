//! Boxes of blocks that plugins read and put down all at once (plugin API 0.82).

use super::plugin_templates::{mirrored, turned};
use super::plugins::{block_input, parse_snbt, snbt, state_string};
use super::update::fl;
use super::*;
use crate::command::args::BlockInput;
use crate::data::blocks::flag;
use crate::game::mob::poi;
use crate::nbt::Compound;
use crate::plugin as pl;
use crate::world::bulk::KEEP;
use crate::world::worldgen::structure::piece::{Mirror, Rotation, mirror_state, rotate_state};

/// How many blocks go at a time.
const MOST: u64 = 1 << 20;
/// Where more than this many blocks of a chunk change, clients get the whole chunk again: that is
/// less to send, and less work for them.
const WHOLE: usize = 1024;

/// The states that are blocks and nothing else (`World::set_section`): no block entity, no
/// place of interest, nothing of the game's or a plugin's that wants to know when they go.
fn plain() -> &'static [bool] {
    static PLAIN: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    PLAIN.get_or_init(|| {
        let r = registry();
        let is = |s: u16| {
            !r.info(s).has(flag::BLOCK_ENTITY)
                && !r.is_custom(s)
                && poi::kind_of(s).is_none()
                && interact::ib(s) == interact::Ib::None
                && !crate::world::is_nether_portal(s)
        };
        (0..r.state_count()).map(|s| is(s as u16)).collect()
    })
}

/// The box between two corners: its lowest corner, its highest, how many blocks it has.
fn between(a: [i32; 3], b: [i32; 3]) -> ([i32; 3], [i32; 3], u64) {
    let (lo, hi) = ([0, 1, 2].map(|i| a[i].min(b[i])), [0, 1, 2].map(|i| a[i].max(b[i])));
    (lo, hi, (0..3).map(|i| hi[i].abs_diff(lo[i]) as u64 + 1).fold(1, u64::saturating_mul))
}

fn too_many(n: u64) -> String {
    format!("{n} blocks are too many at a time: at most {MOST}")
}

/// Where the blocks of an area come to lie. x and z of what comes out lead to a place in a layer
/// of the area.
struct Lie {
    /// How far it goes along x and z when it lies there.
    width: i32,
    depth: i32,
    first: i32,
    along_x: i32,
    along_z: i32,
}

impl Lie {
    fn new(width: i32, depth: i32, mirror: Mirror, turn: Rotation) -> Lie {
        let place = |ox: i32, oz: i32| {
            let (x, z) = match turn {
                Rotation::None => (ox, oz),
                Rotation::Cw90 => (oz, depth - 1 - ox),
                Rotation::Cw180 => (width - 1 - ox, depth - 1 - oz),
                Rotation::Ccw90 => (width - 1 - oz, ox),
            };
            match mirror {
                Mirror::None => x + z * width,
                Mirror::LeftRight => x + (depth - 1 - z) * width,
                Mirror::FrontBack => width - 1 - x + z * width,
            }
        };
        let first = place(0, 0);
        let (w, d) = if matches!(turn, Rotation::Cw90 | Rotation::Ccw90) { (depth, width) } else { (width, depth) };
        Lie { width: w, depth: d, first, along_x: place(1, 0) - first, along_z: place(0, 1) - first }
    }

    fn place(&self, x: i32, z: i32) -> i32 {
        self.first + x * self.along_x + z * self.along_z
    }
}

pub(super) fn turned_block(block: &str, turn: pl::TemplateTurn, mirror: pl::TemplateMirror) -> Result<String, String> {
    Ok(state_string(rotate_state(mirror_state(block_input(block)?.state, mirrored(mirror)), turned(turn))))
}

impl Sim {
    pub(super) fn plug_read_blocks(&mut self, from: pl::BlockPos, to: pl::BlockPos) -> Result<pl::BlockArea, String> {
        if from.dimension != to.dimension {
            return Err("the corners are in two dimensions".into());
        }
        let (lo, hi, count) = between([from.x, from.y, from.z], [to.x, to.y, to.z]);
        if count > MOST {
            return Err(too_many(count));
        }
        self.plug_block(from)?;
        self.plug_block(to)?;
        if !self.all_loaded(lo, hi) {
            return Err("not all of it is loaded".into());
        }
        let [width, height, depth] = [0, 1, 2].map(|i| (hi[i] - lo[i] + 1) as usize);
        let mut blocks = vec![0u16; count as usize];
        let mut palette: Vec<u16> = Vec::new();
        let mut number: rustc_hash::FxHashMap<u16, u16> = Default::default();
        let mut holds: Vec<u32> = Vec::new();
        let bottom = crate::world::min_y();
        for cz in lo[2] >> 4..=hi[2] >> 4 {
            for cx in lo[0] >> 4..=hi[0] >> 4 {
                let (x0, x1) = (lo[0].max(cx * 16), hi[0].min(cx * 16 + 15));
                let (z0, z1) = (lo[2].max(cz * 16), hi[2].min(cz * 16 + 15));
                self.world.with_loaded_chunk(ChunkPos { x: cx, z: cz }, |c| {
                    for sy in lo[1] >> 4..=hi[1] >> 4 {
                        let (pal, idx) = c.sections[(sy * 16 - bottom) as usize >> 4].blocks.compact();
                        // The number each state of the section has in the area, once it is met.
                        let mut known = vec![None; pal.len()];
                        for y in lo[1].max(sy * 16)..=hi[1].min(sy * 16 + 15) {
                            for z in z0..=z1 {
                                let row = (y - lo[1]) as usize * width * depth + (z - lo[2]) as usize * width;
                                for x in x0..=x1 {
                                    let i = idx.as_ref().map_or(0, |idx| idx[(y as usize & 15) << 8 | (z as usize & 15) << 4 | x as usize & 15] as usize);
                                    let (n, be) = *known[i].get_or_insert_with(|| {
                                        let n = *number.entry(pal[i]).or_insert_with(|| {
                                            palette.push(pal[i]);
                                            palette.len() as u16 - 1
                                        });
                                        (n, registry().info(pal[i]).has(flag::BLOCK_ENTITY))
                                    });
                                    let at = row + (x - lo[0]) as usize;
                                    blocks[at] = n;
                                    if be {
                                        holds.push(at as u32);
                                    }
                                }
                            }
                        }
                    }
                });
            }
        }
        holds.sort_unstable();
        let mut data = Vec::with_capacity(holds.len());
        for at in holds {
            let i = at as usize;
            let pos = [lo[0] + (i % width) as i32, lo[1] + (i / (width * depth)) as i32, lo[2] + (i / width % depth) as i32];
            if let Ok(d) = self.data_get_root(&commands::data::DataTarget::Block(pos)) {
                data.push((at, snbt(d)));
            }
        }
        let palette = palette.into_iter().map(state_string).collect();
        Ok(pl::BlockArea { width: width as u32, height: height as u32, depth: depth as u32, palette, blocks, data })
    }

    pub(super) fn plug_set_blocks(&mut self, at: pl::BlockPos, area: &pl::BlockArea, how: pl::AreaPlacing) -> Result<u32, String> {
        let (w, h, d) = (area.width as u64, area.height as u64, area.depth as u64);
        let count = w.saturating_mul(h).saturating_mul(d);
        if count > MOST {
            return Err(too_many(count));
        }
        if count != area.blocks.len() as u64 {
            return Err(format!("{} blocks are not {w} x {h} x {d}", area.blocks.len()));
        }
        let (mirror, turn) = (mirrored(how.mirror), turned(how.turn));
        let lie = Lie::new(w as i32, d as i32, mirror, turn);
        // What each number stands for, as it lies there.
        let mut palette: Vec<Option<BlockInput>> = Vec::with_capacity(area.palette.len());
        for name in &area.palette {
            palette.push(match name.as_str() {
                "" => None,
                name => {
                    let mut b = block_input(name)?;
                    let state = rotate_state(mirror_state(b.state, mirror), turn);
                    if state != b.state {
                        // (What was said of it lies otherwise now.)
                        b.props.iter_mut().for_each(|(k, v)| {
                            if let Some(now) = registry().prop(state, k) {
                                *v = now.to_string();
                            }
                        });
                    }
                    Some(BlockInput { state, ..b })
                }
            });
        }
        if let Some(n) = area.blocks.iter().find(|n| **n as usize >= palette.len()) {
            return Err(format!("there is no block {n} in a palette of {}", palette.len()));
        }
        let mut holds: HashMap<i32, Compound> = HashMap::new();
        for (place, data) in &area.data {
            if *place as usize >= area.blocks.len() {
                return Err(format!("there is no place {place} among {} blocks", area.blocks.len()));
            }
            holds.insert(*place as i32, parse_snbt(data)?);
        }
        if count == 0 {
            return Ok(0);
        }
        let far = pl::BlockPos { x: at.x.saturating_add(lie.width - 1), y: at.y.saturating_add(h as i32 - 1), z: at.z.saturating_add(lie.depth - 1), ..at };
        let (lo, hi) = (self.plug_block(at)?, self.plug_block(far)?);
        if !self.all_loaded(lo, hi) {
            return Err("not all of it is loaded".into());
        }
        let layer = (w * d) as i32;
        let place = |x: i32, y: i32, z: i32| (y - lo[1]) * layer + lie.place(x - lo[0], z - lo[2]);
        if how.updates {
            return Ok(self.set_blocks_with_updates(lo, hi, |x, y, z| {
                let i = place(x, y, z);
                let b = palette[area.blocks[i as usize] as usize].as_ref()?;
                Some((b, holds.get(&i)))
            }));
        }

        let states: Vec<u16> = palette.iter().map(|b| b.as_ref().map_or(KEEP, |b| b.state)).collect();
        // Those that have data in their name, and those that have some of their own.
        let named = palette.iter().flatten().any(|b| b.nbt.is_some());
        let mut changed = 0;
        let mut whole: Vec<ChunkPos> = Vec::new();
        let mut boxes: Vec<([i32; 3], [i32; 3])> = Vec::new();
        for cz in lo[2] >> 4..=hi[2] >> 4 {
            for cx in lo[0] >> 4..=hi[0] >> 4 {
                let pos = ChunkPos { x: cx, z: cz };
                let from = [cx * 16, 0, cz * 16];
                let (a, b) = ([lo[0].max(from[0]), lo[1], lo[2].max(from[2])], [hi[0].min(from[0] + 15), hi[1], hi[2].min(from[2] + 15)]);
                let mut sections: Vec<(i32, Vec<(u16, u16)>)> = Vec::new();
                for sy in lo[1] >> 4..=hi[1] >> 4 {
                    let (y0, y1) = (lo[1].max(sy * 16), hi[1].min(sy * 16 + 15));
                    let mut new = [KEEP; 4096];
                    for y in y0..=y1 {
                        for z in a[2]..=b[2] {
                            let mut i = place(a[0], y, z);
                            for x in a[0]..=b[0] {
                                new[(y as usize & 15) << 8 | (z as usize & 15) << 4 | x as usize & 15] = states[area.blocks[i as usize] as usize];
                                i += lie.along_x;
                            }
                        }
                    }
                    let done = self.world.set_section(pos, sy, &new, plain());
                    for &i in &done.left {
                        let p = [from[0] + (i as i32 & 15), sy * 16 + (i as i32 >> 8), from[2] + (i as i32 >> 4 & 15)];
                        let b = BlockInput { state: new[i as usize], props: Vec::new(), nbt: None };
                        changed += self.place_input(&b, p, true) as u32;
                    }
                    if !done.was.is_empty() {
                        boxes.push(([a[0], y0, a[2]], [b[0], y1, b[2]]));
                        sections.push((sy, done.was));
                    }
                }
                let n: usize = sections.iter().map(|s| s.1.len()).sum();
                changed += n as u32;
                if n > WHOLE {
                    whole.push(pos);
                    continue;
                }
                for (sy, was) in sections {
                    for (i, old) in was {
                        self.changed_quietly([from[0] + (i as i32 & 15), sy * 16 + (i as i32 >> 8), from[2] + (i as i32 >> 4 & 15)], old);
                    }
                }
            }
        }
        if !holds.is_empty() || named {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    for x in lo[0]..=hi[0] {
                        let i = place(x, y, z);
                        let Some(b) = &palette[area.blocks[i as usize] as usize] else { continue };
                        if let Some(data) = holds.remove(&i).or_else(|| b.nbt.clone()) {
                            self.place_input(&BlockInput { state: b.state, props: Vec::new(), nbt: Some(data) }, [x, y, z], true);
                        }
                    }
                }
            }
        }
        if !whole.is_empty() {
            self.broadcast(Event::ChunksAgain(whole.into()));
        }
        self.send_block_changes();
        self.plugin_glow_keep_near(boxes.into_iter());
        Ok(changed)
    }

    /// The same as `/fill` does it, block after block.
    fn set_blocks_with_updates<'a>(
        &mut self,
        lo: [i32; 3],
        hi: [i32; 3],
        block: impl Fn(i32, i32, i32) -> Option<(&'a BlockInput, Option<&'a Compound>)>,
    ) -> u32 {
        let mut changed = Vec::new();
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                for x in lo[0]..=hi[0] {
                    let Some((b, data)) = block(x, y, z) else { continue };
                    let old = self.world.get_block(x, y, z);
                    let placed = match data {
                        Some(data) => self.place_input(&BlockInput { nbt: Some(data.clone()), ..b.clone() }, [x, y, z], false),
                        None => self.place_input(b, [x, y, z], false),
                    };
                    if placed {
                        changed.push(([x, y, z], old));
                    }
                }
            }
        }
        for &(at, old) in &changed {
            self.update_neighbours_on_block_set(at, old);
        }
        self.send_block_changes();
        changed.len() as u32
    }
}
