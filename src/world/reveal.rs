//! What a Bedrock player who comes near is told of a chunk that was shown from afar.
//!
//! The real chunk could be sent whole, as it is on Java. But Bedrock's game throws away what it
//! had of a chunk that comes a second time and draws it anew, and until it has done that there
//! is a hole: a player on their way saw the land flash wherever the real chunks began. A change
//! of single blocks does no such thing, and from outside a surface chunk is the real one but for
//! a few of them. So the player is told of those that differ: first of what can be seen from
//! outside, and of the caves and ores only when they are close (`bedrock/conn/unveil.rs`).

use super::chunk::Chunk;
use super::far::FarChunk;
use super::{ChunkPos, LiveChunk, World, hollow, packing};
use std::sync::Arc;

/// Places in one section: its index, and y << 8 | z << 4 | x of each.
pub type Places = (usize, Box<[u16]>);

/// Where the real chunk holds another block than what was shown from afar.
#[derive(Default)]
pub struct Unlike {
    /// What can be seen from outside.
    pub open: Vec<Places>,
    /// What is in the ground.
    pub hidden: Vec<Places>,
}

impl Unlike {
    fn new(shown: &Chunk, real: &Chunk) -> Unlike {
        let (seen_then, seen_now) = (hollow::seen(shown), hollow::seen(real));
        let mut out = Unlike::default();
        for (si, (a, b)) in shown.sections.iter().zip(real.sections.iter()).enumerate() {
            let (pa, ia) = a.blocks.compact();
            let (pb, ib) = b.blocks.compact();
            if ia.is_none() && ib.is_none() && pa == pb {
                continue;
            }
            let (mut open, mut hidden) = (Vec::new(), Vec::new());
            for i in 0..4096 {
                if pa[ia.as_ref().map_or(0, |v| v[i]) as usize] == pb[ib.as_ref().map_or(0, |v| v[i]) as usize] {
                    continue;
                }
                let seen = |l: &Option<Vec<hollow::Layer>>| l.as_ref().is_none_or(|l| l[si * 16 + (i >> 8)][i >> 4 & 15] >> (i & 15) & 1 != 0);
                if seen(&seen_then) || seen(&seen_now) { &mut open } else { &mut hidden }.push(i as u16);
            }
            for (list, to) in [(open, &mut out.open), (hidden, &mut out.hidden)] {
                if !list.is_empty() {
                    to.push((si, list.into()));
                }
            }
        }
        out
    }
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
        for c in [&mut shown, &mut real] {
            c.recompute_heightmaps();
            light::relight_chunk_standalone(c);
        }
        let u = Unlike::new(&shown, &real);
        let count = |l: &Vec<Places>| l.iter().map(|(_, l)| l.len()).sum::<usize>();
        assert_eq!((count(&u.open), count(&u.hidden)), (12, 2));
        let near = told(&shown, &real, &[&u.open]);
        assert_eq!((near.get(4, 66, 4), near.get(6, 66, 4), near.get(8, 20, 8)), (0, log, STONE));
        let all = told(&shown, &real, &[&u.open, &u.hidden]);
        assert!((0..100 * 256).all(|i| all.get(i & 15, i >> 8, i >> 4 & 15) == real.get(i & 15, i >> 8, i >> 4 & 15)));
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
        let (mut open, mut hidden) = (0, 0);
        for (&p, shown) in around.iter().zip(&shown) {
            wait("the difference", &mut || w.unlike_ready(p, shown).is_some());
            let (u, real) = (w.unlike_ready(p, shown).unwrap(), w.real_chunk(p).unwrap());
            let all = told(&shown.chunk.glance(), &real, &[&u.open, &u.hidden]);
            for (si, (a, b)) in all.sections.iter().zip(real.sections.iter()).enumerate() {
                assert!((0..4096).all(|i| a.blocks.get(i) == b.blocks.get(i)), "chunk {p:?}, section {si}");
            }
            open += u.open.iter().map(|(_, l)| l.len()).sum::<usize>();
            hidden += u.hidden.iter().map(|(_, l)| l.len()).sum::<usize>();
        }
        eprintln!("9 chunks: {open} blocks to be seen from outside, {hidden} in the ground");
        assert!(hidden > 9 * 1000 && open * 4 < hidden, "{open} open, {hidden} hidden");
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
