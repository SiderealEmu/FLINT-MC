//! What a Bedrock player who comes near is told of a chunk that was shown from afar.
//!
//! The real chunk could be sent whole, as it is on Java. But Bedrock's game throws away what it
//! had of a chunk that comes a second time and draws it anew, and until it has done that there
//! is a hole: a player on their way saw the land flash wherever the real chunks began. A change
//! of single blocks does no such thing, and from outside a surface chunk is the real one but for
//! a few of them. So the player is told of those that differ: first of what can be seen from
//! outside, and of the ground when they come near or are in a cave from which it can be seen
//! (`bedrock/conn/unveil.rs`, with `Ways`).

use super::chunk::Chunk;
use super::encode::bedrock_water_layer;
use super::far::FarChunk;
use super::{ChunkPos, LiveChunk, World, hollow, packing};
use std::sync::Arc;

/// Places in one section: its index, and y << 8 | z << 4 | x of each.
pub type Places = (usize, Box<[u16]>);

/// For each section of a chunk, through which of its sides one can look out who looks in at
/// another: a bit for each pair of sides (`way`).
pub type Ways = Arc<[u16]>;

/// The sides of a section, opposite ones next to each other: west, east, down, up, north, south.
pub const SIDES: [[i32; 3]; 6] = [[-1, 0, 0], [1, 0, 0], [0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1]];

/// The bit in `Ways` for the way between two sides of a section.
pub fn way(a: usize, b: usize) -> u16 {
    let (a, b) = (a.min(b), a.max(b));
    1 << (a * (11 - a) / 2 + b - a - 1)
}

/// Whether one can look through a block.
pub fn clear(state: u16) -> bool {
    hollow::clear(state).0
}

/// The place next to place `i` of a section, if it is in the same one.
pub fn beside(i: usize, [x, y, z]: [i32; 3]) -> Option<usize> {
    let i = i as i32;
    let (x, y, z) = ((i & 15) + x, (i >> 8) + y, (i >> 4 & 15) + z);
    [x, y, z].iter().all(|v| (0..16).contains(v)).then_some((y << 8 | z << 4 | x) as usize)
}

/// The ways through all sections of a chunk, through air, water, leaves and the like.
fn ways(c: &Chunk) -> Ways {
    const ALL: u16 = (1 << 15) - 1;
    let mut out = Vec::with_capacity(c.sections.len());
    for s in c.sections.iter() {
        let (palette, idx) = s.blocks.compact();
        let clear: Vec<bool> = palette.iter().map(|&v| clear(v)).collect();
        let Some(idx) = idx.filter(|_| clear.contains(&true) && clear.contains(&false)) else {
            out.push(if clear.contains(&true) { ALL } else { 0 });
            continue;
        };
        // Places that were not looked at yet and can be looked through.
        let mut left: [bool; 4096] = std::array::from_fn(|i| clear[idx[i] as usize]);
        let (mut found, mut todo) = (0, Vec::new());
        for from in 0..4096 {
            // (A cave that touches no side is not seen from outside.)
            let edge = [from & 15, from >> 4 & 15, from >> 8].iter().any(|v| *v == 0 || *v == 15);
            if !edge || !std::mem::take(&mut left[from]) {
                continue;
            }
            let mut sides = [false; 6];
            todo.push(from);
            while let Some(i) = todo.pop() {
                for (axis, step) in [1, 256, 16].into_iter().enumerate() {
                    let at = i / step & 15;
                    for (end, side, to) in [(0, axis * 2, i.wrapping_sub(step)), (15, axis * 2 + 1, i + step)] {
                        if at == end {
                            sides[side] = true;
                        } else if std::mem::take(&mut left[to]) {
                            todo.push(to);
                        }
                    }
                }
            }
            for a in 0..6 {
                for b in a + 1..6 {
                    if sides[a] && sides[b] {
                        found |= way(a, b);
                    }
                }
            }
            if found == ALL {
                break;
            }
        }
        out.push(found);
    }
    out.into()
}

/// Where the real chunk holds another block than what was shown from afar.
pub struct Unlike {
    /// What can be seen from outside, but for what can only be seen through a chunk beside this one
    /// (`seen_from_beside`).
    pub open: Vec<Places>,
    /// What can be seen in caves: their air, water and walls. (And what was shown as no rock.)
    pub caves: Vec<Places>,
    /// What is in the rock, with nothing but rock around it.
    pub buried: Vec<Places>,
    /// Where the block that was shown has water in it, and the real one has none. (These are among the
    /// others.)
    pub dry: Vec<Places>,
    /// The ways through the real chunk.
    pub ways: Ways,
}

impl Unlike {
    fn new(shown: &Chunk, real: &Chunk) -> Unlike {
        let (seen_then, seen_now) = (hollow::seen(shown, false), hollow::seen(real, false));
        let mut out = Unlike { open: Vec::new(), caves: Vec::new(), buried: Vec::new(), dry: Vec::new(), ways: ways(real) };
        for (si, (a, b)) in shown.sections.iter().zip(real.sections.iter()).enumerate() {
            let (pa, ia) = a.blocks.compact();
            let (pb, ib) = b.blocks.compact();
            if ia.is_none() && ib.is_none() && pa == pb {
                continue;
            }
            let (mut open, mut caves, mut buried, mut dry) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            let wet = |pal: &[u16]| -> Vec<bool> { pal.iter().map(|&v| bedrock_water_layer(v)).collect() };
            let (wet_then, wet_now) = (wet(&pa), wet(&pb));
            let rock_then: Vec<bool> = pa.iter().map(|&v| super::buried::rock(v)).collect();
            let clear: Vec<bool> = pb.iter().map(|&v| clear(v)).collect();
            // (What is beside it in the next chunk or section is not looked at: see `beside`.)
            let clear = |i: usize| clear[ib.as_ref().map_or(0, |v| v[i]) as usize];
            for i in 0..4096 {
                let (a, b) = (ia.as_ref().map_or(0, |v| v[i]) as usize, ib.as_ref().map_or(0, |v| v[i]) as usize);
                if pa[a] == pb[b] {
                    continue;
                }
                if wet_then[a] && !wet_now[b] {
                    dry.push(i as u16);
                }
                let seen = |l: &Option<Vec<hollow::Layer>>| l.as_ref().is_none_or(|l| l[si * 16 + (i >> 8)][i >> 4 & 15] >> (i & 15) & 1 != 0);
                let list = if seen(&seen_then) || seen(&seen_now) {
                    &mut open
                } else if clear(i) || !rock_then[a] || SIDES.iter().any(|&s| beside(i, s).is_some_and(clear)) {
                    &mut caves
                } else {
                    &mut buried
                };
                list.push(i as u16);
            }
            for (list, to) in [(open, &mut out.open), (caves, &mut out.caves), (buried, &mut out.buried), (dry, &mut out.dry)] {
                if !list.is_empty() {
                    to.push((si, list.into()));
                }
            }
        }
        out
    }
}

/// Which of these places of a chunk can be seen from outside through the chunk beside it that lies in
/// direction `to` and looks like `beside`.
pub fn seen_from_beside(list: &Places, beside: &Chunk, to: [i32; 3]) -> impl Iterator<Item = u16> {
    let [x, _, z] = to;
    // (One step over the side is 15 steps back in the other chunk.)
    let at_the_side = move |i: usize| self::beside(i, to).is_none();
    let over = move |i: usize| self::beside(i, [-15 * x, 0, -15 * z]).expect("it is at the side");
    list.1.iter().copied().filter(move |&i| at_the_side(i as usize) && hollow::open(beside, list.0, over(i as usize)))
}

impl World {
    /// Where the real chunk at `pos` differs from `shown`, which a client has of it. None: the
    /// real chunk or the answer is not there yet, and `chunks_ready` tells when it is.
    pub fn unlike_ready(self: &Arc<Self>, pos: ChunkPos, shown: &Arc<FarChunk>) -> Option<Arc<Unlike>> {
        loop {
            if !self.is_loaded(pos) {
                if self.pending[pos.shard()].lock().contains_key(&pos) || self.packing.has(pos, packing::REAL) {
                    return None;
                }
                if !self.saved(pos) {
                    // The template, or to be generated.
                    self.try_live_viewed(pos)?;
                }
            } else if let Some(u) = shown.unlike.get() {
                return Some(u.clone());
            }
            {
                let mut asked = self.packing.unlike.lock();
                let list = asked.entry(pos).or_default();
                if !list.iter().any(|s| Arc::ptr_eq(s, shown)) {
                    list.push(shown.clone());
                }
            }
            if !self.pack(pos, packing::REAL) {
                return None;
            }
        }
    }

    /// Work out what was asked for with `unlike_ready`.
    pub(super) fn find_unlike(&self, pos: ChunkPos, live: &LiveChunk) {
        let asked = self.packing.unlike.lock().remove(&pos).unwrap_or_default();
        if asked.is_empty() {
            return;
        }
        let real = live.chunk.glance();
        for shown in asked {
            shown.unlike.get_or_init(|| Arc::new(Unlike::new(&shown.chunk.glance(), &real)));
            shown.chunk.put_away();
        }
    }

    /// The blocks of a chunk that is loaded for real.
    pub fn real_chunk(&self, pos: ChunkPos) -> Option<Arc<Chunk>> {
        self.loaded(pos).map(|l| l.chunk.glance())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::registry;
    use crate::data::generated::STONE;
    use crate::world::GenOptions;
    use crate::world::far::FarOptions;
    use crate::world::light;
    use crate::world::view::Viewer;
    use std::time::{Duration, Instant};

    /// `shown` with the blocks of `real` in all places of `lists`.
    fn told(shown: &Chunk, real: &Chunk, lists: &[&Vec<Places>]) -> Chunk {
        let mut c = shown.clone();
        for (si, list) in lists.iter().flat_map(|l| l.iter()) {
            for &i in list.iter() {
                let v = real.sections[*si].blocks.get(i as usize);
                c.sections[*si].blocks.set(i as usize, v, crate::world::chunk::BLOCK_MIN_BITS);
            }
        }
        c
    }

    /// A tree that stands elsewhere is told of as soon as somebody is near, an ore and a cave
    /// in the ground are not; and with both told, nothing differs any more.
    #[test]
    fn what_can_be_seen_comes_first() {
        let state = |n: &str| registry().block(n).expect("a block").default;
        let (log, ore) = (state("oak_log"), state("iron_ore"));
        let mut shown = Chunk::empty(0);
        for i in 0..64 * 256 {
            shown.set(i & 15, i >> 8, i >> 4 & 15, STONE);
        }
        let mut real = shown.clone();
        for y in 64..70 {
            shown.set(4, y, 4, log);
            real.set(6, y, 4, log);
        }
        real.set(8, 20, 8, ore);
        real.set(8, 21, 8, 0);
        real.set(8, 28, 8, ore);
        for c in [&mut shown, &mut real] {
            c.recompute_heightmaps();
            light::relight_chunk_standalone(c);
        }
        let u = Unlike::new(&shown, &real);
        let count = |l: &Vec<Places>| l.iter().map(|(_, l)| l.len()).sum::<usize>();
        assert_eq!((count(&u.open), count(&u.caves), count(&u.buried)), (12, 2, 1));
        let near = told(&shown, &real, &[&u.open]);
        assert_eq!((near.get(4, 66, 4), near.get(6, 66, 4), near.get(8, 20, 8)), (0, log, STONE));
        let all = told(&shown, &real, &[&u.open, &u.caves, &u.buried]);
        assert!((0..100 * 256).all(|i| all.get(i & 15, i >> 8, i >> 4 & 15) == real.get(i & 15, i >> 8, i >> 4 & 15)));
    }

    /// What lies at the side of a chunk is seen from outside only where the chunk beside it is open to
    /// daylight, and water that is no more is told of.
    #[test]
    fn sides_are_seen_through_the_chunk_beside() {
        let state = |n: &str| registry().block(n).expect("a block").default;
        let (ore, grass) = (state("iron_ore"), state("seagrass"));
        let mut shown = Chunk::empty(0);
        for i in 0..64 * 256 {
            shown.set(i & 15, i >> 8, i >> 4 & 15, STONE);
        }
        let mut real = shown.clone();
        let mut west = shown.clone();
        // A lake in the chunk to the west, deeper than light goes, and two caves below, one of them wet.
        let water = crate::data::generated::WATER;
        (30 * 256..60 * 256).for_each(|i| _ = west.set(i & 15, i >> 8, i >> 4 & 15, water));
        (60 * 256..64 * 256).for_each(|i| _ = west.set(i & 15, i >> 8, i >> 4 & 15, 0));
        west.set(15, 20, 8, 0);
        west.set(15, 10, 8, water);
        for (x, y) in [(0, 10), (0, 20), (0, 29), (0, 30), (0, 62), (1, 50), (15, 50)] {
            real.set(x, y, 8, ore);
        }
        shown.set(5, 30, 5, grass);
        for c in [&mut shown, &mut real, &mut west] {
            c.recompute_heightmaps();
            light::relight_chunk_standalone(c);
        }
        let u = Unlike::new(&shown, &real);
        assert!(u.open.is_empty());
        let seen = |to| -> Vec<[usize; 3]> {
            let parts = u.caves.iter().chain(&u.buried);
            let places = parts.flat_map(|p| seen_from_beside(p, &west, to).map(|i| (p.0, i as usize)).collect::<Vec<_>>());
            places.map(|(si, i)| [i & 15, si * 16 + (i >> 8), i >> 4 & 15]).collect()
        };
        assert_eq!(seen([-1, 0, 0]), [[0, 30, 8], [0, 62, 8]]);
        assert_eq!(seen([1, 0, 0]), [[15, 50, 8]]);
        assert_eq!(u.dry.len(), 1);
        assert_eq!((u.dry[0].0, &u.dry[0].1[..]), (1, &[14 << 8 | 5 << 4 | 5][..]));
        assert!(u.caves.iter().any(|c| c.0 == 1 && c.1.contains(&(14 << 8 | 5 << 4 | 5))), "it was shown as no rock");
    }

    /// A tunnel through a section is a way between the sides it ends at, and no other.
    #[test]
    fn ways_through_a_section() {
        let mut c = Chunk::empty(0);
        for i in 0..64 * 256 {
            c.set(i & 15, i >> 8, i >> 4 & 15, STONE);
        }
        // From the west to the east side, one that ends in the rock, and one from below upwards
        // that comes out to the north.
        (0..16).for_each(|x| _ = c.set(x, 20, 8, 0));
        (0..9).for_each(|x| _ = c.set(x, 40, 8, 0));
        (48..56).for_each(|y| _ = c.set(3, y, 5, 0));
        (0..6).for_each(|z| _ = c.set(3, 55, z, 0));
        let w = ways(&c);
        assert_eq!(&w[..5], &[0, way(0, 1), 0, way(2, 4), (1 << 15) - 1]);
        let mut all: Vec<u16> = (0..6).flat_map(|a| (a + 1..6).map(move |b| way(a, b))).collect();
        assert!(all.iter().all(|w| w.count_ones() == 1) && way(5, 2) == way(2, 5));
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 15);
    }

    /// Land made from the seed: what a player was shown of a chunk and what they are told of when
    /// they come near make the real chunk, also when it was saved and forgotten in between.
    #[test]
    fn surface_chunks_become_the_real_ones() {
        if !std::path::Path::new("cache").exists() && std::env::var("FLINT_CACHE").is_err() {
            eprintln!("skipped: no vanilla data");
            return;
        }
        let dir = std::env::temp_dir().join(format!("flint-reveal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 3, far: Some(FarOptions { real_distance: 2, view_distance: 6 }), generator_settings: None };
        let w = World::open_with(&dir, 1, 256, &opts).unwrap();
        let wait = |what: &str, ready: &mut dyn FnMut() -> bool| {
            let t = Instant::now();
            while !ready() {
                assert!(t.elapsed() < Duration::from_secs(120), "{what} never came");
                std::thread::sleep(Duration::from_millis(3));
            }
        };
        let at = ChunkPos { x: 40, z: -30 };
        let mut player = Viewer::default();
        player.look_far(&w, ChunkPos { x: at.x + 5, z: at.z }, 2, 6);
        let around: Vec<ChunkPos> = (0..9).map(|i| ChunkPos { x: at.x + i % 3 - 1, z: at.z + i / 3 - 1 }).collect();
        let mut shown = Vec::new();
        for &p in &around {
            wait("a surface chunk", &mut || w.bedrock_far_ready(p).is_some());
            shown.push(w.bedrock_far_ready(p).unwrap().1.expect("nobody was here"));
        }
        player.look_far(&w, at, 2, 6);
        let (mut open, mut caves, mut buried) = (0, 0, 0);
        for (&p, shown) in around.iter().zip(&shown) {
            wait("the difference", &mut || w.unlike_ready(p, shown).is_some());
            let (u, real) = (w.unlike_ready(p, shown).unwrap(), w.real_chunk(p).unwrap());
            let all = told(&shown.chunk.glance(), &real, &[&u.open, &u.caves, &u.buried]);
            for (si, (a, b)) in all.sections.iter().zip(real.sections.iter()).enumerate() {
                assert!((0..4096).all(|i| a.blocks.get(i) == b.blocks.get(i)), "chunk {p:?}, section {si}");
            }
            open += u.open.iter().map(|(_, l)| l.len()).sum::<usize>();
            caves += u.caves.iter().map(|(_, l)| l.len()).sum::<usize>();
            buried += u.buried.iter().map(|(_, l)| l.len()).sum::<usize>();
        }
        eprintln!("9 chunks: {open} blocks to be seen from outside, {caves} in caves, {buried} in the rock");
        assert!(buried > 9 * 1000 && (open + caves) * 3 < buried, "{open} open, {caves} in caves, {buried} buried");
        // It is in the world's files now, and who comes gets no surface chunk but this one.
        let changed = [at.x * 16 + 8, 200, at.z * 16 + 8];
        w.set_block(changed[0], changed[1], changed[2], STONE);
        w.save_all();
        w.unload_idle(0);
        assert!(!w.is_loaded(at));
        wait("the saved chunk", &mut || w.bedrock_far_ready(at).is_some());
        let saved = w.bedrock_far_ready(at).unwrap().1.expect("it is not loaded");
        assert!(!Arc::ptr_eq(&saved, &shown[4]));
        for from in [&saved, &shown[4]] {
            wait("the difference", &mut || w.unlike_ready(at, from).is_some());
        }
        let u = w.unlike_ready(at, &saved).unwrap();
        assert!(u.open.is_empty(), "a saved chunk looks the same from afar");
        assert!(w.packing.unlike.lock().is_empty());
        w.stop_generation();
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
