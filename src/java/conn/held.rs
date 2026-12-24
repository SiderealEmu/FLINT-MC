//! The chunks a Java client has, and which of them it may keep out of view.
//!
//! A client has room for chunks two further out than its view (`ClientChunkCache`: the view
//! distance and three more, where the view is one more than the distance). It draws none of
//! them, and drops them when it is told to. Vanilla tells it as soon as a chunk is out of view
//! and sends the whole chunk again when the player steps back over the chunk border they just
//! crossed, as somebody does all day who works around one place. Here the client keeps what it
//! has room for, hears of blocks that change in there as in every chunk it has, and is sent
//! nothing when it comes back.
//!
//! Light is the one thing a client cannot keep right in all of them. It works out light by
//! itself where blocks change, but at the edge of what it has light can come in from a chunk it
//! does not have. Vanilla sends the light of a chunk at the edge each time it changes. No client
//! draws a chunk before it has all those around it, so here it is sent once, when the chunk is
//! no longer at the edge and its light has changed (`World::light_since`), or the client has
//! forgotten some of it with the chunk beside (`World::light_from_beside`).

use crate::world::ChunkPos;
use crate::world::view::View;
use rustc_hash::FxHashMap;

/// How far out of view a chunk may be for the client to keep it.
pub const KEPT: i32 = 2;

#[derive(Default)]
pub struct Held {
    /// The chunks, each with the number of the world's last change (`World::edits_begun`) from
    /// before its light was last sent.
    chunks: FxHashMap<ChunkPos, u64>,
    /// Those that have been without one of the chunks around them since then, and whether one
    /// was taken from them.
    edge: FxHashMap<ChunkPos, bool>,
    /// What was in view when `turn` was last called.
    view: Option<View>,
}

impl Held {
    #[inline]
    pub fn contains(&self, p: &ChunkPos) -> bool {
        self.chunks.contains_key(p)
    }

    pub fn iter(&self) -> impl Iterator<Item = &ChunkPos> {
        self.chunks.keys()
    }

    /// The client has another world now.
    pub fn clear(&mut self) {
        *self = Held::default();
    }

    /// The client was sent a chunk as it was after this change, or later.
    pub fn insert(&mut self, p: ChunkPos, change: u64) {
        self.chunks.insert(p, change);
        // (`surrounded` tells whether it is.)
        self.edge.insert(p, false);
    }

    pub fn remove(&mut self, p: &ChunkPos) -> bool {
        self.edge.remove(p);
        let was = self.chunks.remove(p).is_some();
        if was {
            for n in around(*p).filter(|n| self.chunks.contains_key(n)) {
                self.edge.insert(n, true);
            }
        }
        was
    }

    /// The player sees `view` from now on: the chunks the client has no room for any more (they
    /// are gone from here), and those that have come back into view.
    pub fn turn(&mut self, view: View) -> (Vec<ChunkPos>, Vec<ChunkPos>) {
        let before = self.view.replace(view);
        let gone: Vec<ChunkPos> = self.iter().copied().filter(|p| !view.has(*p, KEPT)).collect();
        for p in &gone {
            self.remove(p);
        }
        let back = self.iter().copied().filter(|p| view.has(*p, 0) && before.is_some_and(|b| !b.has(*p, 0))).collect();
        (gone, back)
    }

    /// The chunks in view that have come to have all those around them, each with the change
    /// its light is known from, and whether one was taken from them.
    pub fn surrounded(&mut self) -> Vec<(ChunkPos, u64, bool)> {
        let Some(view) = self.view else { return Vec::new() };
        let mut found = Vec::new();
        self.edge.retain(|p, lost| {
            let whole = view.has(*p, 0) && around(*p).all(|n| self.chunks.contains_key(&n));
            if whole {
                found.push((*p, self.chunks[p], *lost));
            }
            !whole
        });
        found
    }

    /// The client was sent the light a chunk had after this change, or later.
    pub fn lit(&mut self, p: ChunkPos, change: u64) {
        if let Some(c) = self.chunks.get_mut(&p) {
            *c = change;
        }
    }
}

/// The eight chunks around one.
fn around(p: ChunkPos) -> impl Iterator<Item = ChunkPos> {
    (0..9).filter(|i| *i != 4).map(move |i| ChunkPos { x: p.x + i % 3 - 1, z: p.z + i / 3 - 1 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustc_hash::FxHashSet;

    /// What vanilla's `ClientChunkCache` keeps of it all.
    struct Client {
        center: ChunkPos,
        range: i32,
        slots: std::collections::HashMap<(i32, i32), ChunkPos>,
    }

    impl Client {
        fn slot(&self, p: ChunkPos) -> (i32, i32) {
            let n = self.range * 2 + 1;
            (p.x.rem_euclid(n), p.z.rem_euclid(n))
        }
        fn in_range(&self, p: ChunkPos) -> bool {
            (p.x - self.center.x).abs() <= self.range && (p.z - self.center.z).abs() <= self.range
        }
        fn has(&self, p: ChunkPos) -> bool {
            self.in_range(p) && self.slots.get(&self.slot(p)) == Some(&p)
        }
    }

    /// Wherever players go, the client has every chunk it is said to have and no other, however
    /// few it is sent again.
    #[test]
    fn a_client_has_room_for_what_it_keeps() {
        for radius in [2, 3, 10, 32] {
            let mut n = radius as u32;
            let mut any = |far: i32| {
                n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (n >> 16) as i32 % (far * 2 + 1) - far
            };
            let mut c = Client { center: ChunkPos { x: 0, z: 0 }, range: radius.max(2) + 3, slots: Default::default() };
            let (mut held, mut sent, mut again) = (Held::default(), 0, 0);
            let (mut at, mut seen): (_, FxHashSet<ChunkPos>) = (c.center, Default::default());
            for step in 0..400 {
                // A few steps this way and that, and now and then a long way.
                let far = if step % 50 == 49 { 40 } else { 1 };
                at = ChunkPos { x: at.x + any(far), z: at.z + any(far) };
                let view = View::java(at, radius);
                let (gone, _) = held.turn(view);
                for p in gone {
                    assert!(c.has(p), "{p:?} is dropped too late");
                    let slot = c.slot(p);
                    c.slots.remove(&slot);
                }
                c.center = at;
                for p in view.chunks() {
                    if !held.contains(&p) {
                        assert!(c.in_range(p));
                        let slot = c.slot(p);
                        assert!(c.slots.insert(slot, p).is_none(), "a chunk nobody dropped");
                        held.insert(p, 0);
                        sent += 1;
                        again += !seen.insert(p) as i32;
                    }
                }
                assert!(held.iter().all(|p| c.has(*p)));
                assert_eq!(held.iter().count(), c.slots.len());
            }
            assert!(again < sent, "{again} of {sent} at {radius}");
        }
    }

    /// Nothing is sent to somebody who goes back and forth, and a chunk is asked for its light
    /// once it has been at the edge and is not any more.
    #[test]
    fn who_comes_back_finds_everything_there() {
        let mut held = Held::default();
        let view = |x| View::java(ChunkPos { x, z: 0 }, 5);
        let fill = |held: &mut Held, x: i32, change| {
            let new: Vec<ChunkPos> = view(x).chunks().into_iter().filter(|p| !held.contains(p)).collect();
            new.iter().for_each(|p| held.insert(*p, change));
            new.len()
        };
        held.turn(view(0));
        assert!(fill(&mut held, 0, 1) > 100);
        let all = held.surrounded();
        assert!(all.contains(&(ChunkPos { x: 5, z: 0 }, 1, false)) && !all.iter().any(|(p, ..)| p.x == 6), "the outermost are at the edge");
        assert!(held.surrounded().is_empty());
        // Two steps away and back.
        for x in [1, 2, 1, 0] {
            let (gone, _) = held.turn(view(x));
            assert!(gone.is_empty());
            fill(&mut held, x, 2);
        }
        // A third step costs the row at the other side, and the rows before it come back.
        held.surrounded();
        for x in [1, 2, 3] {
            let (gone, _) = held.turn(view(x));
            assert_eq!(gone.contains(&ChunkPos { x: -6, z: 0 }), x == 3, "{gone:?}");
            assert!(gone.iter().all(|p| p.x <= 0));
            fill(&mut held, x, 3);
        }
        assert!(held.surrounded().iter().all(|(p, ..)| p.x > 0));
        for x in [2, 1, 0] {
            let (_, back) = held.turn(view(x));
            assert_eq!(back.iter().filter(|p| p.z == 0).map(|p| p.x).collect::<Vec<_>>(), if x > 0 { vec![x - 6] } else { vec![] });
            fill(&mut held, x, 4);
        }
        // The one that stayed was at the edge meanwhile, and is not now.
        assert!(held.surrounded().contains(&(ChunkPos { x: -5, z: 0 }, 1, true)));
    }
}
