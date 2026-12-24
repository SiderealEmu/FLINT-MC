//! Blocks one player is shown in place of the real ones (plugins' `show-blocks`). The game keeps
//! which they are and hears the clicks on them (`sim/plugin_mirages.rs`); the player's connection
//! keeps those of the dimension they are in, and puts them wherever it would send the real block.
//! Structures far away are shown the same way (`shade`), where the world has air.

use super::SectionChange;
use super::shade::Shades;
use crate::data::behavior;
use crate::world::chunk::Chunk;
use crate::world::{ChunkPos, World};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The blocks a client is shown in the dimension it is in, by chunk.
#[derive(Default)]
pub struct Mirages {
    chunks: HashMap<ChunkPos, BTreeMap<[i32; 3], u16>>,
    /// Moving structures as blocks.
    pub shades: Shades,
    pub late: Late,
}

/// Places whose new look the client has yet to be told. What a plugin shows may change everywhere
/// from tick to tick (a sea with waves). A weak device, and whoever plays over a slow line, is told
/// of fewer of the steps: each time how the places look then.
#[derive(Default)]
pub struct Late {
    /// And whether it is told of Bedrock's second layer there (`Event::BlockChanged::layer`).
    places: BTreeMap<[i32; 3], bool>,
    /// Not before then.
    next: Option<Instant>,
}

const TICK: Duration = Duration::from_millis(50);
/// Ticks do not come to the millisecond.
const SLACK: Duration = Duration::from_millis(20);

impl Late {
    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    pub fn add(&mut self, pos: [i32; 3], layer: bool) {
        *self.places.entry(pos).or_default() |= layer;
    }

    /// The client is about to be told of the real block there. Whether it was to be told of the
    /// second layer.
    pub fn drop(&mut self, pos: [i32; 3]) -> bool {
        self.places.remove(&pos).unwrap_or_default()
    }

    /// The places to tell of now, which happens once in `every` ticks, and only if there is `room`
    /// on the line.
    pub fn take(&mut self, now: Instant, every: u8, room: bool) -> BTreeMap<[i32; 3], bool> {
        if self.is_empty() || self.next.is_some_and(|t| now < t) {
            return BTreeMap::new();
        }
        if !room {
            self.next = Some(now + TICK);
            return BTreeMap::new();
        }
        self.next = (every > 1).then(|| now + TICK * every as u32 - SLACK);
        std::mem::take(&mut self.places)
    }

    /// When to ask again, if some wait.
    pub fn next_due(&self) -> Option<Instant> {
        self.next.filter(|_| !self.is_empty())
    }
}

impl Mirages {
    /// Whether the client is shown everything as it is.
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty() && self.shades.is_empty()
    }

    /// What a plugin shows in place of the block at `pos`, if anything.
    pub fn at(&self, pos: [i32; 3]) -> Option<u16> {
        if self.chunks.is_empty() {
            return None;
        }
        self.chunks.get(&ChunkPos::of_block(pos[0], pos[2]))?.get(&pos).copied()
    }

    /// What to show for the block at `pos`, which really is `state`.
    pub fn shown(&self, pos: [i32; 3], state: u16) -> u16 {
        let shade = || behavior::air(state).then(|| self.shades.at(pos)).flatten();
        self.at(pos).or_else(shade).unwrap_or(state)
    }

    pub fn set(&mut self, pos: [i32; 3], state: Option<u16>) {
        let chunk = ChunkPos::of_block(pos[0], pos[2]);
        match state {
            Some(state) => {
                self.chunks.entry(chunk).or_default().insert(pos, state);
            }
            None => {
                if let Some(c) = self.chunks.get_mut(&chunk) {
                    c.remove(&pos);
                    if c.is_empty() {
                        self.chunks.remove(&chunk);
                    }
                }
            }
        }
    }

    /// What to show in one chunk, which the client just got as it really is.
    pub fn of_chunk(&self, chunk: ChunkPos, world: &World) -> Vec<([i32; 3], u16)> {
        let mut out = Vec::new();
        self.shades.of_chunk(chunk, &mut out);
        if !out.is_empty() {
            let real = world.glance(chunk);
            out.retain(|&(pos, _)| behavior::air(block(real.as_deref(), world, pos)));
        }
        out.extend(self.chunks.get(&chunk).into_iter().flatten().map(|(&p, &s)| (p, s)));
        out
    }

    /// What to send for changes of `shades`: what is to be seen at each place now. (Where the world
    /// has a block, that stays as the client has it.)
    pub fn after(&self, changes: Vec<([i32; 3], Option<u16>)>, world: &World) -> Vec<([i32; 3], u16)> {
        let mut last: Option<(ChunkPos, Option<Arc<Chunk>>)> = None;
        let now = |(pos, _): ([i32; 3], Option<u16>)| {
            let chunk = ChunkPos::of_block(pos[0], pos[2]);
            if last.as_ref().is_none_or(|l| l.0 != chunk) {
                last = Some((chunk, world.glance(chunk)));
            }
            let real = block(last.as_ref().and_then(|l| l.1.as_deref()), world, pos);
            (behavior::air(real) && self.at(pos).is_none()).then(|| (pos, self.shown(pos, real)))
        };
        changes.into_iter().filter_map(now).collect()
    }

    pub fn clear(&mut self) {
        self.chunks.clear();
        self.shades.clear();
        self.late.places.clear();
    }
}

/// Blocks to show, those of a chunk section together.
pub fn by_section(list: &[([i32; 3], u16)]) -> impl Iterator<Item = SectionChange> {
    let mut sections: BTreeMap<[i32; 3], BTreeMap<u16, u16>> = BTreeMap::new();
    for &(pos, state) in list {
        sections.entry(SectionChange::section_of(pos)).or_default().insert(SectionChange::pack(pos), state);
    }
    sections.into_iter().map(|(section, blocks)| SectionChange::new(section, blocks.into_iter().map(|(at, state)| (at, state, true)).collect()))
}

/// The block at `pos` in its chunk. Structures fly where there is air: so it is taken for that
/// where the chunk is not at hand.
fn block(chunk: Option<&Chunk>, world: &World, [x, y, z]: [i32; 3]) -> u16 {
    match chunk {
        Some(c) if world.dim.contains_y(y) => c.at(x, y, z),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_steps_become_one_for_who_is_behind() {
        let (mut late, start) = (Late::default(), Instant::now());
        let at = |ticks: u32| start + TICK * ticks;
        let mut tell = |tick, every, room, pos: &[i32]| {
            pos.iter().for_each(|&x| late.add([x, 0, 0], x == 2));
            let told: Vec<_> = late.take(at(tick), every, room).into_iter().map(|(p, layer)| (p[0], layer)).collect();
            (told, late.next_due().map(|t| (t + SLACK - start).as_millis() / 50))
        };
        // Who copes hears of each step at once.
        assert_eq!(tell(0, 1, true, &[1]), (vec![(1, false)], None));
        assert_eq!(tell(0, 1, true, &[1, 2]), (vec![(1, false), (2, true)], None));
        assert_eq!(tell(0, 1, true, &[]), (vec![], None));
        // A weak device hears of the first at once, and of what comes then together.
        assert_eq!(tell(10, 6, true, &[1]), (vec![(1, false)], None));
        assert_eq!(tell(11, 6, true, &[2]), (vec![], Some(16)));
        assert_eq!(tell(14, 6, true, &[1, 2]), (vec![], Some(16)));
        assert_eq!(tell(16, 6, true, &[]), (vec![(1, false), (2, true)], None));
        // Nothing goes on a full line. It is looked at again a tick later.
        assert_eq!(tell(30, 1, false, &[3]), (vec![], Some(31)));
        assert_eq!(tell(31, 1, true, &[4]), (vec![(3, false), (4, false)], None));
        // The real block is there again.
        late.add([2, 0, 0], true);
        assert!(late.drop([2, 0, 0]) && !late.drop([2, 0, 0]) && late.is_empty());
    }
}
