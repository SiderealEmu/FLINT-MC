//! Moving structures seen from far away. Clients draw entities only up to some distance (a
//! structure's blocks are entities to them: `mob::decor::moving`), but blocks as far as they
//! have chunks. So a player who does not have a structure's entities is shown it as blocks
//! that only their client knows, in its chunks, standing the way the structure stands. The
//! game says where those are (`sim/structure_shades.rs`); the player's connection keeps them
//! here and puts them where the world has air.

use crate::world::ChunkPos;
use std::cmp::Ordering;
use std::sync::Arc;
use uuid::Uuid;

/// Bedrock draws entities about this many chunks far, somewhat less on one device and more on
/// another; past it, blocks take over even from a structure whose entities the client has. Where
/// it draws both they are in the same place.
const BEDROCK_ENTITIES: i32 = 4;
/// The blocks of a structure that moves are behind its entities, so the two would be seen as two
/// structures, one of which stands still most of the time. Past this many chunks no device draws
/// the entities.
const BEDROCK_MOVING: i32 = 6;

/// Where a structure's blocks can be seen, in the order of `order`.
pub type Cells = Arc<[Cell]>;
pub type Cell = ([i32; 3], u16);

/// What a player is told of one structure.
#[derive(Clone, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Shade {
    pub id: Uuid,
    /// Nothing: it is gone.
    pub cells: Option<Cells>,
    /// The player's client has the structure's entities.
    pub near: bool,
    /// It moves, or does not stand the way blocks stand.
    pub moves: bool,
}

/// By chunk, then from one block to the next.
pub fn order(a: &[i32; 3], b: &[i32; 3]) -> Ordering {
    let key = |p: &[i32; 3]| (p[0] >> 4, p[2] >> 4, *p);
    key(a).cmp(&key(b))
}

struct One {
    id: Uuid,
    cells: Cells,
    near: bool,
    moves: bool,
    /// Those of the cells the client is shown.
    drawn: Vec<Cell>,
    /// The chunks those lie in: the lowest and the highest x and z.
    chunks: [i32; 4],
}

/// The structures of the dimension a client is in.
#[derive(Default)]
pub struct Shades {
    list: Vec<One>,
    /// Bedrock: the chunk the player is in (`near` structures are drawn far from it).
    around: Option<ChunkPos>,
}

/// Blocks to show from now on (None: the real one again).
pub type Changes = Vec<([i32; 3], Option<u16>)>;

impl Shades {
    /// The block a structure has at `pos`, if the client is shown one there.
    pub fn at(&self, pos: [i32; 3]) -> Option<u16> {
        let c = ChunkPos::of_block(pos[0], pos[2]);
        self.list.iter().filter(|o| o.reaches(c)).find_map(|o| Some(o.drawn[o.drawn.binary_search_by(|d| order(&d.0, &pos)).ok()?].1))
    }

    /// Those in one chunk, which the client just got.
    pub fn of_chunk(&self, chunk: ChunkPos, out: &mut Vec<Cell>) {
        for o in self.list.iter().filter(|o| o.reaches(chunk)) {
            let from = o.drawn.partition_point(|(p, _)| (p[0] >> 4, p[2] >> 4) < (chunk.x, chunk.z));
            out.extend(o.drawn[from..].iter().take_while(|(p, _)| ChunkPos::of_block(p[0], p[2]) == chunk));
        }
    }

    /// A structure moved, came, went, or is shown another way now.
    pub fn set(&mut self, s: &Shade) -> Changes {
        let mut changes = Vec::new();
        let at = self.list.iter().position(|o| o.id == s.id);
        match (&s.cells, at) {
            (Some(cells), at) => {
                let i = at.unwrap_or_else(|| {
                    self.list.push(One { id: s.id, cells: cells.clone(), near: s.near, moves: s.moves, drawn: Vec::new(), chunks: [0; 4] });
                    self.list.len() - 1
                });
                let o = &mut self.list[i];
                (o.cells, o.near, o.moves) = (cells.clone(), s.near, s.moves);
                o.draw(self.around, &mut changes);
            }
            (None, Some(i)) => {
                let o = self.list.swap_remove(i);
                changes.extend(o.drawn.iter().map(|(p, _)| (*p, None)));
            }
            (None, None) => {}
        }
        self.settle(&mut changes);
        changes
    }

    /// A Bedrock player is in another chunk.
    pub fn look_from(&mut self, chunk: ChunkPos) -> Changes {
        let mut changes = Vec::new();
        if self.around != Some(chunk) {
            self.around = Some(chunk);
            for o in self.list.iter_mut().filter(|o| o.near) {
                o.draw(self.around, &mut changes);
            }
            self.settle(&mut changes);
        }
        changes
    }

    /// Where one structure went, another may still be.
    fn settle(&self, changes: &mut Changes) {
        if !self.list.is_empty() {
            for (p, state) in changes.iter_mut().filter(|c| c.1.is_none()) {
                *state = self.at(*p);
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }
}

impl One {
    fn reaches(&self, c: ChunkPos) -> bool {
        let [x0, z0, x1, z1] = self.chunks;
        !self.drawn.is_empty() && (x0..=x1).contains(&c.x) && (z0..=z1).contains(&c.z)
    }

    /// Work out what the client is shown now, and what of that is new to it.
    fn draw(&mut self, around: Option<ChunkPos>, changes: &mut Changes) {
        let far = if self.moves { BEDROCK_MOVING } else { BEDROCK_ENTITIES };
        let shown = |p: &[i32; 3]| {
            !self.near
                || around.is_some_and(|a| {
                    let (dx, dz) = ((p[0] >> 4) - a.x, (p[2] >> 4) - a.z);
                    dx * dx + dz * dz > far * far
                })
        };
        let now: Vec<Cell> = self.cells.iter().filter(|(p, _)| shown(p)).copied().collect();
        let was = std::mem::take(&mut self.drawn);
        // Both are in the same order: go through them together.
        let (mut a, mut b) = (was.iter().peekable(), now.iter().peekable());
        loop {
            let step = match (a.peek(), b.peek()) {
                (None, None) => break,
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (Some(a), Some(b)) => order(&a.0, &b.0),
            };
            let old = if step != Ordering::Greater { a.next() } else { None };
            let new = if step != Ordering::Less { b.next() } else { None };
            match (old, new) {
                (Some(&(p, _)), None) => changes.push((p, None)),
                (old, Some(&(p, state))) if old.is_none_or(|o| o.1 != state) => changes.push((p, Some(state))),
                _ => {}
            }
        }
        self.chunks = now.iter().fold([i32::MAX, i32::MAX, i32::MIN, i32::MIN], |[x0, z0, x1, z1], (p, _)| {
            let (x, z) = (p[0] >> 4, p[2] >> 4);
            [x0.min(x), z0.min(z), x1.max(x), z1.max(z)]
        });
        self.drawn = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(list: &[([i32; 3], u16)]) -> Option<Cells> {
        let mut l = list.to_vec();
        l.sort_by(|a, b| order(&a.0, &b.0));
        Some(l.into())
    }

    fn sorted(mut c: Changes) -> Changes {
        c.sort();
        c
    }

    #[test]
    fn only_what_changed_is_sent() {
        let (one, two) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut s = Shades::default();
        let a = [([0, 70, 0], 5), ([-1, 70, 0], 6), ([40, 70, 9], 7)];
        assert_eq!(s.set(&Shade { id: one, cells: cells(&a), near: false, moves: false }).len(), 3);
        // One block on: what stays is not sent again.
        let b = [([1, 70, 0], 5), ([0, 70, 0], 6), ([40, 70, 9], 7)];
        let c = s.set(&Shade { id: one, cells: cells(&b), near: false, moves: false });
        assert_eq!(sorted(c), [([-1, 70, 0], None), ([0, 70, 0], Some(6)), ([1, 70, 0], Some(5))]);
        assert_eq!((s.at([0, 70, 0]), s.at([-1, 70, 0]), s.at([40, 70, 9])), (Some(6), None, Some(7)));
        let mut there = Vec::new();
        s.of_chunk(ChunkPos { x: 0, z: 0 }, &mut there);
        s.of_chunk(ChunkPos { x: 1, z: 0 }, &mut there);
        assert_eq!(there, [([0, 70, 0], 6), ([1, 70, 0], 5)]);
        // Another one in the same place shows when the first goes.
        assert_eq!(s.set(&Shade { id: two, cells: cells(&[([0, 70, 0], 9)]), near: false, moves: false }).len(), 1);
        let c = s.set(&Shade { id: one, cells: None, near: false, moves: false });
        assert_eq!(sorted(c), [([0, 70, 0], Some(9)), ([1, 70, 0], None), ([40, 70, 9], None)]);
        s.set(&Shade { id: two, cells: None, near: false, moves: false });
        assert!(s.is_empty());
    }

    #[test]
    fn entities_take_over_near_by() {
        let id = Uuid::from_u128(1);
        let long: Vec<Cell> = (0..200).map(|x| ([x, 70, 0], 1)).collect();
        let mut s = Shades::default();
        // Java: all of it or nothing.
        assert_eq!(s.set(&Shade { id, cells: cells(&long), near: false, moves: false }).len(), 200);
        assert_eq!(s.set(&Shade { id, cells: cells(&long), near: true, moves: false }).iter().filter(|c| c.1.is_none()).count(), 200);
        // Bedrock: what is past the chunks entities are drawn in stays blocks.
        assert_eq!(s.look_from(ChunkPos { x: 0, z: 0 }).len(), 200 - 5 * 16);
        assert!(s.at([79, 70, 0]).is_none() && s.at([80, 70, 0]).is_some());
        // A chunk on: one more is made of entities.
        assert_eq!(s.look_from(ChunkPos { x: 1, z: 0 }), (80..96).map(|x| ([x, 70, 0], None)).collect::<Vec<_>>());
        assert!(s.look_from(ChunkPos { x: 1, z: 0 }).is_empty());
    }

    /// A moving ship was seen twice from some way off: as entities, and as blocks that came after
    /// them every two seconds.
    #[test]
    fn what_moves_is_shown_one_way_only() {
        let id = Uuid::from_u128(1);
        let ship: Vec<Cell> = (70..90).map(|x| ([x, 70, 0], 1)).collect();
        let mut s = Shades::default();
        s.look_from(ChunkPos { x: 0, z: 0 });
        let shade = |cells: &[Cell], near, moves| Shade { id, cells: self::cells(cells), near, moves };
        // At rest: blocks where not every device draws the entities.
        assert_eq!(s.set(&shade(&ship, true, false)).len(), 10);
        // She sails: those go, and none come where she goes.
        assert_eq!(s.set(&shade(&ship, true, true)), (80..90).map(|x| ([x, 70, 0], None)).collect::<Vec<_>>());
        let on: Vec<Cell> = ship.iter().map(|(p, b)| ([p[0] + 5, p[1], p[2]], *b)).collect();
        assert!(s.set(&shade(&on, true, true)).is_empty());
        // Without the entities she is blocks, moving or not.
        assert_eq!(s.set(&shade(&on, false, true)).len(), 20);
        // The far end of a very long one is out of sight as entities anyway.
        let long: Vec<Cell> = (0..200).map(|x| ([x, 70, 0], 1)).collect();
        s.set(&shade(&long, true, true));
        assert!(s.at([111, 70, 0]).is_none() && s.at([112, 70, 0]).is_some());
    }
}
