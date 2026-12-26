//! What maps show of the land, kept for a while: the colour, the height and the water of each of a
//! chunk's columns.
//!
//! A map in the hand looks at a sixteenth of all columns within 128 blocks in each tick, and nearly
//! all of them are as they were. So they are looked at again only once something in their chunk has
//! changed. A chunk that is not in memory is asked for once: nobody changes it while it lies on the
//! disk. (Vanilla waits for it, and has it read anew every time a map looks there. Here a map is
//! drawn on when the land has come.)

use rustc_hash::FxHashMap;

use super::{color_of, fluid_color_of, tints};
use crate::data::blocks::{flag, registry};
use crate::data::generated as ids;
use crate::world::chunk::{Chunk, HM_WORLD_SURFACE};
use crate::world::dim::Dim;
use crate::world::{ChunkPos, World};

/// So long (in seconds) a chunk that is not in memory is known to be as it was last seen: changed
/// ones stay longer than that.
const KNOWN: u32 = 10;

/// One column of blocks, as a map shows it.
#[derive(Clone, Copy, Default)]
pub struct Column {
    /// Of the block that shows, above the bottom of the room for blocks.
    pub height: u16,
    /// How many blocks of water (or lava) are there, if it is that which shows.
    pub depth: u16,
    pub color: u8,
    /// Bedrock's own colour of it (see [`tints`]).
    pub tint: u8,
}

struct Known {
    /// The change to the chunk after which it was looked at.
    edit: u64,
    /// When it was seen last that this is so.
    at: u32,
    /// Those of the 16 rows (by x) that have been looked at.
    rows: u16,
    /// By x, then z.
    columns: Box<[Column; 256]>,
}

#[derive(Default)]
pub struct Land(FxHashMap<(Dim, ChunkPos), Known>);

impl Land {
    /// The columns of a chunk, by x and then z; of the rows from `x` on `many` are right. None: the
    /// chunk is not there yet, it was asked for.
    pub fn of(&mut self, world: &World, pos: ChunkPos, x: usize, many: usize) -> Option<&[Column; 256]> {
        let now = world.look_at_clock();
        let k = self.0.entry((world.dim(), pos)).or_insert_with(|| Known { edit: 0, at: now, rows: 0, columns: Box::new([Column::default(); 256]) });
        match world.last_edit(pos) {
            Some(e) if e != k.edit => (k.edit, k.rows) = (e, 0),
            None if now.saturating_sub(k.at) > KNOWN => k.rows = 0,
            _ => {}
        }
        k.at = now;
        let asked = (u16::MAX >> (16 - many)) << x;
        if asked & !k.rows != 0 {
            if !world.load_if_ready(pos) {
                return None;
            }
            // (Those known from before it lay on the disk are right still.)
            k.edit = world.last_edit(pos)?;
            let (chunk, _) = world.blocks_if_loaded(pos)?;
            for x in (x..x + many).filter(|x| k.rows & 1 << x == 0) {
                for z in 0..16 {
                    k.columns[x * 16 + z] = look(&chunk, x as i32, z as i32);
                }
            }
            k.rows |= asked;
        }
        Some(&k.columns)
    }

    /// Forget the land no map has looked at for a while.
    pub fn tidy(&mut self, now: u32) {
        if !self.0.is_empty() {
            self.0.retain(|_, k| now.saturating_sub(k.at) <= KNOWN);
            crate::memory::slim(&mut self.0);
        }
    }
}

/// Vanilla `MapItem.update` of one column: `getHeight` (the top block that is not air), then down past
/// blocks that show nothing.
fn look(ch: &Chunk, x: i32, z: i32) -> Column {
    let r = registry();
    let low = ch.dim.min_y() - crate::world::min_y();
    let mut y = ch.heightmaps.get(HM_WORLD_SURFACE, (z * 16 + x) as usize) as i32;
    let mut state = ids::BEDROCK;
    if y <= low {
        y = low;
    } else {
        loop {
            y -= 1;
            state = ch.get(x, y, z);
            if color_of(state) != 0 || y <= low {
                break;
            }
        }
    }
    let tint = |kind| tints::tint(kind, || ch.biome(x, y + crate::world::min_y(), z));
    if y > low && r.info(state).has(flag::HAS_FLUID) {
        let (mut solid, mut depth) = (y - 1, 0);
        loop {
            let below = ch.get(x, solid, z);
            solid -= 1;
            depth += 1;
            if !(solid > low && r.info(below).has(flag::HAS_FLUID)) {
                break;
            }
        }
        let color = fluid_color_of(state);
        return Column { height: y as u16, depth, color, tint: tint(tints::of_fluid(color)) };
    }
    Column { height: y as u16, depth: 0, color: color_of(state), tint: tint(tints::of(state)) }
}
