//! Which structures stand where, from what the chunks keep of theirs (vanilla
//! `StructureManager`): the mobs that come in a structure, black cats, the loot and
//! advancement predicates.
//!
//! Vanilla goes from a chunk's references to the chunks the structures start in, and through
//! all pieces, for every question. Here a loaded chunk keeps the boxes that reach into it, made
//! when they are first asked for: a structure's start never changes once its chunk is made.

use super::worldgen::structure::{Adapt, registry};
use super::chunk::Chunk;
use super::{ChunkPos, LiveChunk, World};
use crate::nbt::{Compound, Tag};

/// From its lowest corner to its highest, both inside.
pub type Bounds = [i32; 6];

/// A structure as one chunk sees it.
#[derive(Debug, Clone)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Site {
    /// Its place in `worldgen::structure::registry()`.
    pub def: usize,
    /// `StructureStart.getBoundingBox`.
    whole: Bounds,
    /// Those of its pieces that reach into the chunk.
    pieces: Box<[Bounds]>,
}

fn inside(b: &Bounds, p: [i32; 3]) -> bool {
    (0..3).all(|i| (b[i]..=b[i + 3]).contains(&p[i]))
}

impl Site {
    /// The block is in the box around the whole structure.
    pub fn holds(&self, p: [i32; 3]) -> bool {
        inside(&self.whole, p)
    }
    /// The lowest and the highest corner of that box.
    pub fn corners(&self) -> [[i32; 3]; 2] {
        let w = self.whole;
        [[w[0], w[1], w[2]], [w[3], w[4], w[5]]]
    }
    /// `StructureManager.structureHasPieceAt`.
    pub fn piece_at(&self, p: [i32; 3]) -> bool {
        self.pieces.iter().any(|b| inside(b, p))
    }
}

/// The boxes of a saved start's pieces.
pub fn pieces_of(start: &Compound) -> Vec<Bounds> {
    let bounds = |p: &Tag| match p.as_compound()?.get("BB")? {
        Tag::IntArray(b) => b[..].try_into().ok(),
        _ => None,
    };
    start.list("Children").unwrap_or(&[]).iter().filter_map(bounds).collect()
}

/// `StructureStart.getBoundingBox`: around all pieces, and 12 blocks more where the ground is
/// made to fit the structure. None for a start without pieces.
pub fn around(def: usize, pieces: &[Bounds]) -> Option<Bounds> {
    let more = if registry().defs[def].adapt != Adapt::None { 12 } else { 0 };
    let mut all = *pieces.first()?;
    for b in pieces {
        for i in 0..3 {
            all[i] = all[i].min(b[i]);
            all[i + 3] = all[i + 3].max(b[i + 3]);
        }
    }
    Some([all[0] - more, all[1] - more, all[2] - more, all[3] + more, all[4] + more, all[5] + more])
}

/// The saved starts of a chunk's structures.
pub fn starts(extra: &Compound) -> Option<&Compound> {
    extra.compound("structures")?.compound("starts")
}

/// Which structures reach into a chunk, by where they start, if any does.
fn references(l: &LiveChunk) -> Option<Compound> {
    l.chunk.read().extra.see().compound("structures")?.compound("References").filter(|r| !r.0.is_empty()).cloned()
}

impl World {
    /// `f` with the structures a loaded chunk refers to; None if it is not loaded.
    pub fn with_sites<R>(&self, pos: ChunkPos, f: impl FnOnce(&[Site]) -> R) -> Option<R> {
        let l = self.loaded(pos)?;
        Some(self.see_sites(pos, &l, f))
    }

    /// `StructureManager.getStructureWithPieceAt(pos, structures) != null`: a piece of a
    /// structure `f` picks holds the block. Reads the chunk from disk if need be.
    pub fn structure_piece_at(&self, p: [i32; 3], f: impl Fn(usize) -> bool) -> bool {
        let pos = ChunkPos::of_block(p[0], p[2]);
        self.existing(pos).is_some_and(|l| self.see_sites(pos, &l, |all| all.iter().any(|s| f(s.def) && s.piece_at(p))))
    }

    fn see_sites<R>(&self, pos: ChunkPos, l: &LiveChunk, f: impl FnOnce(&[Site]) -> R) -> R {
        // (Played again: as they were found to be. The chunks where they start may be nowhere here.)
        match self.gate.get().filter(|g| !g.writes()) {
            Some(g) => f(g.sites(pos).as_deref().unwrap_or(&[])),
            None => f(self.sites_of(pos, l)),
        }
    }

    /// Whether it is known what a loaded chunk would say: while a game is played again nobody knows before
    /// the first one asks. What is looked up early has to wait for that, too.
    pub fn sites_known(&self, pos: ChunkPos) -> bool {
        let Some(g) = self.gate.get().filter(|g| !g.writes()) else { return true };
        g.sites(pos).is_some() || self.loaded(pos).is_none_or(|l| references(&l).is_none())
    }

    fn sites_of<'a>(&self, pos: ChunkPos, l: &'a LiveChunk) -> &'a [Site] {
        l.sites.get_or_init(|| {
            // (Not held on to: the starts can be in this very chunk.)
            let Some(refs) = references(l) else { return Default::default() };
            let gate = self.gate.get();
            let mut sites = Vec::new();
            for (id, chunks) in &refs.0 {
                let (Some(def), Tag::LongArray(chunks)) = (registry().def(id), chunks) else { continue };
                for &at in chunks {
                    let at = ChunkPos { x: at as i32, z: (at >> 32) as i32 };
                    let pieces = |c: &Chunk| starts(&c.extra.see()).and_then(|s| s.compound(id)).map(pieces_of);
                    // (A journal has what is found here, not the chunk: that would come into memory for
                    // whoever happens to ask first, maybe between two turns.)
                    let pieces = match gate {
                        Some(g) => self.peek_at(g, at).and_then(|c| pieces(&c)),
                        None => self.with_existing_chunk(at, pieces).flatten(),
                    };
                    let pieces = pieces.unwrap_or_default();
                    let Some(whole) = around(def, &pieces) else { continue };
                    let (x, z) = (pos.x * 16, pos.z * 16);
                    let here = |b: &Bounds| b[0] <= x + 15 && b[3] >= x && b[2] <= z + 15 && b[5] >= z;
                    sites.push(Site { def, whole, pieces: pieces.into_iter().filter(here).collect() });
                }
            }
            if let Some(g) = gate {
                g.found_sites(self.dim, pos, &sites);
            }
            sites.into()
        })
    }
}

#[cfg(test)]
impl World {
    /// A structure made of these boxes, before anything asked the chunks about theirs.
    pub fn put_structure(&self, id: &str, pieces: &[Bounds]) {
        let all = around(registry().def(id).unwrap(), pieces).unwrap();
        let home = ChunkPos::of_block(all[0], all[2]);
        let one = |k: &str, v: Tag| {
            let mut c = Compound::new();
            c.insert(k, v);
            Tag::Compound(c)
        };
        let children = pieces.iter().map(|b| one("BB", Tag::IntArray(b.to_vec()))).collect();
        for x in all[0] >> 4..=all[3] >> 4 {
            for z in all[2] >> 4..=all[5] >> 4 {
                let at = ChunkPos { x, z };
                let mut c = Compound::new();
                c.insert("References", one(id, Tag::LongArray(vec![(home.x as u32 as i64) | ((home.z as i64) << 32)])));
                if at == home {
                    c.insert("starts", one(id, one("Children", Tag::List(10, Vec::clone(&children)))));
                }
                let l = self.live(at);
                std::sync::Arc::make_mut(&mut *l.chunk.write()).extra.open().insert("structures", Tag::Compound(c));
                assert!(l.sites.get().is_none(), "asked before");
            }
        }
    }
}
