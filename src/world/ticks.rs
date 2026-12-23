//! Scheduled block and fluid ticks (vanilla `LevelTicks` / `LevelChunkTicks`).
//!
//! Each loaded chunk has its own queue in vanilla drain order (trigger tick, priority, then
//! the order they were scheduled in); a position holds at most one pending tick of a type.
//! Ticks are saved with their chunk (`block_ticks` / `fluid_ticks`, delays relative to the
//! game time) and come back when it loads again. Ticks aimed at chunks that are not loaded
//! are dropped, like vanilla.

use super::ChunkPos;
use crate::nbt::{Compound, Tag};
use std::collections::{BTreeSet, BinaryHeap, HashMap, HashSet};

/// A tick's target: a block (registry index) or a fluid (`behavior::WATER` / `LAVA`).
pub type TickType = u16;

/// The names under which chunks save them: block ticks and fluid ticks.
pub const SAVED: [&str; 2] = ["block_ticks", "fluid_ticks"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Scheduled {
    pub trigger: u64,
    pub priority: i8,
    pub sub: u64,
    pub pos: [i32; 3],
    pub ty: TickType,
}

/// Room for so many ticks is kept in a chunk where none is waiting.
const FEW: usize = 28;

#[derive(Default)]
struct ChunkTicks {
    /// What the chunk came with, in order, as long as nothing happened to it: most chunks that
    /// players see are too far away to tick. `queue` and `keys` are empty until then.
    waiting: Box<[Scheduled]>,
    queue: BTreeSet<Scheduled>,
    keys: HashSet<([i32; 3], TickType)>,
}

impl ChunkTicks {
    fn peek(&self) -> Option<&Scheduled> {
        self.waiting.first().or_else(|| self.queue.first())
    }
    fn iter(&self) -> impl Iterator<Item = &Scheduled> {
        self.waiting.iter().chain(&self.queue)
    }
    /// Something is about to happen to them.
    fn wake(&mut self) {
        for t in std::mem::take(&mut self.waiting) {
            self.keys.insert((t.pos, t.ty));
            self.queue.insert(t);
        }
    }
    fn poll(&mut self) -> Option<Scheduled> {
        self.wake();
        let t = self.queue.pop_first()?;
        self.keys.remove(&(t.pos, t.ty));
        // New land comes with hundreds of ticks, and most of it never has one again. (Where a
        // few come and go all the time, as with redstone, the room for them stays.)
        if self.queue.is_empty() && self.keys.capacity() > FEW {
            self.keys = HashSet::default();
        }
        Some(t)
    }
}

/// One kind of scheduled tick (blocks or fluids) over all loaded chunks.
#[derive(Default)]
pub struct LevelTicks {
    chunks: HashMap<ChunkPos, ChunkTicks>,
    /// The next trigger tick of each chunk with pending ticks.
    next: HashMap<ChunkPos, u64>,
    /// Collected this tick and not run yet (for `willTickThisTick`).
    this_tick: HashSet<([i32; 3], TickType)>,
}

/// Container order for draining: the head with the lowest (priority, sub) first.
struct Head(i8, u64, ChunkPos);
impl PartialEq for Head {
    fn eq(&self, o: &Self) -> bool {
        (self.0, self.1) == (o.0, o.1)
    }
}
impl Eq for Head {}
impl PartialOrd for Head {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Head {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        // BinaryHeap is a max-heap: reverse.
        (o.0, o.1).cmp(&(self.0, self.1))
    }
}

impl LevelTicks {
    fn add_chunk(&mut self, pos: ChunkPos, ticks: Vec<Scheduled>) {
        let c = self.chunks.entry(pos).or_default();
        c.wake();
        let mut seen = std::mem::take(&mut c.keys);
        let mut all: Vec<Scheduled> = std::mem::take(&mut c.queue).into_iter().collect();
        all.extend(ticks.into_iter().filter(|t| seen.insert((t.pos, t.ty))));
        all.sort_unstable();
        c.waiting = all.into();
        if let Some(t) = c.peek() {
            self.next.insert(pos, t.trigger);
        }
    }

    fn remove_chunk(&mut self, pos: ChunkPos) -> Option<Vec<Scheduled>> {
        self.next.remove(&pos);
        self.chunks.remove(&pos).map(|mut c| {
            c.wake();
            c.queue.into_iter().collect()
        })
    }

    /// Schedule unless the same position already has a tick of this type. Returns false when
    /// the chunk is not loaded.
    fn schedule(&mut self, t: Scheduled) -> bool {
        let cp = ChunkPos::of_block(t.pos[0], t.pos[2]);
        let Some(c) = self.chunks.get_mut(&cp) else { return false };
        c.wake();
        if c.keys.insert((t.pos, t.ty)) {
            let was_head = c.peek().is_none_or(|h| t < *h);
            c.queue.insert(t);
            if was_head {
                self.next.insert(cp, t.trigger);
            }
        }
        true
    }

    pub fn has(&self, pos: [i32; 3], ty: TickType) -> bool {
        self.chunks.get(&ChunkPos::of_block(pos[0], pos[2])).is_some_and(|c| c.keys.contains(&(pos, ty)) || c.waiting.iter().any(|t| t.pos == pos && t.ty == ty))
    }

    /// Chunks whose first tick is due at `now`: the ones `collect` asks `ticking` about.
    fn due_chunks(&self, now: u64) -> Vec<ChunkPos> {
        let due = |cp: &ChunkPos| self.chunks.get(cp).and_then(|c| c.peek()).is_some_and(|h| h.trigger <= now);
        self.next.iter().filter(|&(cp, &next)| next <= now && due(cp)).map(|(&cp, _)| cp).collect()
    }

    /// Collect the ticks due at `now` in chunks that `ticking` accepts, in vanilla's run order.
    fn collect(&mut self, now: u64, max: usize, ticking: &mut dyn FnMut(ChunkPos) -> bool) -> Vec<Scheduled> {
        let mut heap = BinaryHeap::new();
        let mut stale = Vec::new();
        for (&cp, next) in self.next.iter_mut() {
            if *next > now {
                continue;
            }
            match self.chunks.get(&cp).and_then(|c| c.peek()) {
                None => stale.push(cp),
                Some(h) if h.trigger > now => *next = h.trigger,
                Some(h) => {
                    if ticking(cp) {
                        heap.push(Head(h.priority, h.sub, cp));
                    }
                }
            }
        }
        for cp in stale {
            self.next.remove(&cp);
        }
        for h in &heap {
            self.next.remove(&h.2);
        }
        let mut out = Vec::new();
        while out.len() < max {
            let Some(Head(_, _, cp)) = heap.pop() else { break };
            let c = self.chunks.get_mut(&cp).expect("collected chunk");
            out.push(c.poll().expect("collected head"));
            // Keep draining this chunk while it stays ahead of the next best one.
            let rival = heap.peek().map(|h| (h.0, h.1));
            while out.len() < max {
                match c.peek() {
                    Some(t) if t.trigger <= now && rival.is_none_or(|r| (t.priority, t.sub) <= r) => out.push(c.poll().unwrap()),
                    _ => break,
                }
            }
            if let Some(t) = c.peek() {
                if t.trigger <= now && out.len() < max {
                    heap.push(Head(t.priority, t.sub, cp));
                } else {
                    self.next.insert(cp, t.trigger);
                }
            }
        }
        for Head(_, _, cp) in heap {
            if let Some(t) = self.chunks.get(&cp).and_then(|c| c.peek()) {
                self.next.insert(cp, t.trigger);
            }
        }
        self.this_tick = out.iter().map(|t| (t.pos, t.ty)).collect();
        out
    }

    pub fn count(&self) -> usize {
        self.chunks.values().map(|c| c.waiting.len() + c.queue.len()).sum()
    }

    /// Drop the pending ticks inside a box, both corners included (vanilla `clearArea`).
    pub fn clear_area(&mut self, min: [i32; 3], max: [i32; 3]) {
        let inside = |p: &[i32; 3]| (0..3).all(|i| p[i] >= min[i] && p[i] <= max[i]);
        for cz in min[2] >> 4..=max[2] >> 4 {
            for cx in min[0] >> 4..=max[0] >> 4 {
                let cp = ChunkPos { x: cx, z: cz };
                let Some(c) = self.chunks.get_mut(&cp) else { continue };
                c.wake();
                c.queue.retain(|t| !inside(&t.pos));
                c.keys.retain(|(p, _)| !inside(p));
                match c.peek() {
                    Some(t) => {
                        self.next.insert(cp, t.trigger);
                    }
                    None => {
                        self.next.remove(&cp);
                    }
                }
            }
        }
        self.this_tick.retain(|(p, _)| !inside(p));
    }
}

/// Block and fluid ticks plus the shared sub-tick counter (vanilla `nextSubTickCount`).
#[derive(Default)]
pub struct Ticks {
    pub blocks: LevelTicks,
    pub fluids: LevelTicks,
    sub: u64,
    /// Where something was scheduled, or changed that is no block, since this was last emptied, while somebody wants to know.
    pub told: Option<Vec<[i32; 3]>>,
}

/// Which queue: blocks or fluids.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Block,
    Fluid,
}

impl Ticks {
    fn level(&mut self, k: Kind) -> &mut LevelTicks {
        match k {
            Kind::Block => &mut self.blocks,
            Kind::Fluid => &mut self.fluids,
        }
    }

    pub fn schedule(&mut self, k: Kind, pos: [i32; 3], ty: TickType, trigger: u64, priority: i8) -> bool {
        let sub = self.sub;
        self.sub += 1;
        if let Some(told) = &mut self.told {
            told.push(pos);
        }
        self.level(k).schedule(Scheduled { trigger, priority, sub, pos, ty })
    }

    pub fn has(&self, k: Kind, pos: [i32; 3], ty: TickType) -> bool {
        match k {
            Kind::Block => self.blocks.has(pos, ty),
            Kind::Fluid => self.fluids.has(pos, ty),
        }
    }

    /// Collected for this tick and not run yet (vanilla `willTickThisTick`).
    pub fn will_tick_this_tick(&self, k: Kind, pos: [i32; 3], ty: TickType) -> bool {
        match k {
            Kind::Block => self.blocks.this_tick.contains(&(pos, ty)),
            Kind::Fluid => self.fluids.this_tick.contains(&(pos, ty)),
        }
    }

    /// A collected tick is about to run (it no longer counts for `will_tick_this_tick`).
    pub fn running(&mut self, k: Kind, t: &Scheduled) {
        self.level(k).this_tick.remove(&(t.pos, t.ty));
    }

    /// Chunks with ticks due at `now`. Work out which of them tick (that reads the world's
    /// chunk locks) before `collect`, with the ticks lock released: World::insert takes a chunk
    /// lock and then the ticks lock, so asking the world inside `collect` can deadlock.
    pub fn due_chunks(&self, k: Kind, now: u64) -> Vec<ChunkPos> {
        match k {
            Kind::Block => self.blocks.due_chunks(now),
            Kind::Fluid => self.fluids.due_chunks(now),
        }
    }

    pub fn collect(&mut self, k: Kind, now: u64, max: usize, ticking: &mut dyn FnMut(ChunkPos) -> bool) -> Vec<Scheduled> {
        self.level(k).collect(now, max, ticking)
    }

    pub fn end_tick(&mut self) {
        self.blocks.this_tick.clear();
        self.fluids.this_tick.clear();
    }

    /// A chunk loaded: its saved ticks join the queues (delays count from `now`).
    pub fn load_chunk(&mut self, pos: ChunkPos, saved: &Compound, now: u64) {
        for (k, key) in [Kind::Block, Kind::Fluid].into_iter().zip(SAVED) {
            let mut list = Vec::new();
            for t in saved.list(key).unwrap_or(&[]) {
                let Some(t) = t.as_compound() else { continue };
                let Some(ty) = t.str("i").and_then(|n| type_id(k, n)) else { continue };
                let (Some(x), Some(y), Some(z)) = (t.int("x"), t.int("y"), t.int("z")) else { continue };
                let delay = t.int("t").unwrap_or(0) as i64;
                let priority = t.int("p").unwrap_or(0).clamp(-3, 3) as i8;
                list.push(Scheduled { trigger: (now as i64 + delay).max(0) as u64, priority, sub: self.sub, pos: [x as i32, y as i32, z as i32], ty });
                self.sub += 1;
            }
            self.level(k).add_chunk(pos, list);
        }
    }

    /// A chunk unloaded.
    pub fn unload_chunk(&mut self, pos: ChunkPos) {
        self.blocks.remove_chunk(pos);
        self.fluids.remove_chunk(pos);
    }

    /// The chunk's pending ticks in vanilla's saved form, written into `c`.
    pub fn save_chunk(&self, pos: ChunkPos, c: &mut Compound, now: u64) {
        for (k, key, level) in [(Kind::Block, SAVED[0], &self.blocks), (Kind::Fluid, SAVED[1], &self.fluids)] {
            let list: Vec<Tag> = level
                .chunks
                .get(&pos)
                .map(|ct| {
                    ct.iter()
                        .map(|t| {
                            let mut e = Compound::new();
                            e.insert("i", Tag::String(type_name(k, t.ty)));
                            e.insert("x", Tag::Int(t.pos[0]));
                            e.insert("y", Tag::Int(t.pos[1]));
                            e.insert("z", Tag::Int(t.pos[2]));
                            e.insert("t", Tag::Int((t.trigger as i64 - now as i64) as i32));
                            e.insert("p", Tag::Int(t.priority as i32));
                            Tag::Compound(e)
                        })
                        .collect()
                })
                .unwrap_or_default();
            c.insert(key, Tag::List(10, list));
        }
    }
}

fn type_id(k: Kind, name: &str) -> Option<TickType> {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    match k {
        Kind::Block => crate::data::blocks::registry().block(name).map(|b| crate::data::blocks::registry().block_index(b.default)),
        Kind::Fluid => match name {
            "water" | "flowing_water" => Some(crate::data::behavior::WATER as u16),
            "lava" | "flowing_lava" => Some(crate::data::behavior::LAVA as u16),
            _ => crate::game::fluid::kind_of(name).map(u16::from),
        },
    }
}

fn type_name(k: Kind, ty: TickType) -> String {
    match k {
        Kind::Block => crate::data::blocks::registry().blocks[ty as usize].id().into_owned(),
        Kind::Fluid => crate::game::fluid::id_of(ty as u8).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drain_order_and_uniqueness() {
        let mut t = Ticks::default();
        let a = ChunkPos { x: 0, z: 0 };
        let b = ChunkPos { x: 1, z: 0 };
        t.load_chunk(a, &Compound::new(), 0);
        t.load_chunk(b, &Compound::new(), 0);
        assert!(t.schedule(Kind::Block, [1, 0, 1], 5, 2, 0));
        assert!(t.schedule(Kind::Block, [17, 0, 1], 5, 2, -1));
        assert!(t.schedule(Kind::Block, [2, 0, 1], 5, 2, 0));
        // Same position and type: ignored.
        assert!(t.schedule(Kind::Block, [1, 0, 1], 5, 1, -3));
        assert!(t.schedule(Kind::Block, [3, 0, 1], 5, 3, 0));
        // Not loaded: dropped.
        assert!(!t.schedule(Kind::Block, [100, 0, 1], 5, 1, 0));
        assert!(t.collect(Kind::Block, 1, 100, &mut |_| true).is_empty());
        let got: Vec<[i32; 3]> = t.collect(Kind::Block, 2, 100, &mut |_| true).iter().map(|s| s.pos).collect();
        assert_eq!(got, vec![[17, 0, 1], [1, 0, 1], [2, 0, 1]]);
        assert!(t.will_tick_this_tick(Kind::Block, [2, 0, 1], 5));
        t.end_tick();
        // Saved and loaded again with the remaining delay.
        let mut c = Compound::new();
        t.save_chunk(a, &mut c, 2);
        t.unload_chunk(a);
        assert!(!t.has(Kind::Block, [3, 0, 1], 5));
        t.load_chunk(a, &c, 10);
        assert!(t.collect(Kind::Block, 10, 100, &mut |_| true).is_empty());
        assert_eq!(t.collect(Kind::Block, 11, 100, &mut |_| true).len(), 1);
    }

    /// A plugin's liquid flows on after a restart: it is saved by its id.
    #[test]
    fn plugins_liquids_are_saved_by_name() {
        let _content = crate::plugin::content::tests::with_test_blocks();
        let own = crate::game::fluid::kind_of(crate::data::blocks::TEST_BRINE).unwrap() as TickType;
        assert_eq!(type_name(Kind::Fluid, own), crate::data::blocks::TEST_BRINE);
        for kind in [own, crate::data::behavior::WATER as TickType, crate::data::behavior::LAVA as TickType] {
            assert_eq!(type_id(Kind::Fluid, type_name(Kind::Fluid, kind).trim_start_matches("minecraft:")), Some(kind));
        }
        assert_eq!(type_id(Kind::Fluid, "vats:gone"), None);
    }
}
