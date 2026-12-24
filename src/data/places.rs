//! Plugin blocks that take several places (plugin API 0.105): a table two blocks long, a
//! wardrobe, a statue.
//!
//! Such a block is one block in the world for each place it takes, all of them states of the
//! same block: its property `part` says which. `0` is its first place, where it was put, and
//! those after it are as far from there as `Custom::places` says, turned as the block is. All
//! that belongs to the block as a whole (its data, what it holds, what it drops, its seats) is
//! in the first place, and what happens to any of the others happens there.
//!
//! `game::sim::whole` puts them down, takes them away and keeps them together.

use super::blocks::{Custom, custom_of, flag, registry};

/// The property that says which of its places a state is.
pub const PART: &str = "part";

/// The most places one block can take: those around its first one, and that.
pub const MOST: usize = 27;

type P = [i32; 3];

/// How far one of a block's places is from its first, for one that faces this way. (Its front is
/// to the north in what its plugin says.)
pub fn turned([x, y, z]: [i8; 3], facing: &str) -> P {
    let (x, y, z) = (x as i32, y as i32, z as i32);
    match facing {
        "east" => [-z, y, x],
        "south" => [-x, y, -z],
        "west" => [z, y, -x],
        _ => [x, y, z],
    }
}

/// The same for a point on it, which lies in the first place's cube if it is 0 to 1 each way.
pub fn turned_point([x, y, z]: [f64; 3], facing: &str) -> [f64; 3] {
    let (x, z) = (x - 0.5, z - 0.5);
    let (x, z) = match facing {
        "east" => (-z, x),
        "south" => (-x, -z),
        "west" => (z, -x),
        _ => (x, z),
    };
    [x + 0.5, y, z + 0.5]
}

/// A block that takes several places, as one of its states says it stands.
#[derive(Clone, Copy)]
pub struct Whole {
    custom: &'static Custom,
    /// The state its first place has.
    first: u16,
    /// Which of its places the state is.
    pub part: usize,
    facing: &'static str,
}

/// What a state is part of. None for a block that takes one place, as nearly all do.
#[inline]
pub fn of(state: u16) -> Option<Whole> {
    if registry().info(state).has(flag::WHOLE) { whole(state) } else { None }
}

fn whole(state: u16) -> Option<Whole> {
    let r = registry();
    let custom = custom_of(state).filter(|c| !c.places.is_empty())?;
    let part = r.prop(state, PART)?.parse().ok()?;
    Some(Whole { custom, first: r.with_prop(state, PART, "0"), part, facing: r.prop(state, "facing").unwrap_or("north") })
}

impl Whole {
    /// How many places it takes.
    pub fn count(self) -> usize {
        1 + self.custom.places.len()
    }

    fn from_first(self, part: usize) -> P {
        part.checked_sub(1).map_or([0; 3], |i| turned(self.custom.places[i], self.facing))
    }

    /// Where its first place is, when the state stands at `p`.
    pub fn first(self, p: P) -> P {
        let [x, y, z] = self.from_first(self.part);
        [p[0] - x, p[1] - y, p[2] - z]
    }

    /// Its places, the first one first, and the state that belongs in each of them, when its
    /// first is at `first`. (Whether there is water in them is as in the state it was asked for.)
    pub fn all(self, first: P) -> impl Iterator<Item = (P, u16)> {
        let r = registry();
        (0..self.count()).map(move |part| {
            let by = self.from_first(part);
            let state = r.with_prop(self.first, PART, r.values(self.first, PART)[part]);
            ([first[0] + by[0], first[1] + by[1], first[2] + by[2]], state)
        })
    }

    /// Whether another state is of the same block and stands the same way, so that the two can be
    /// parts of one.
    pub fn goes_with(self, other: u16) -> Option<usize> {
        let r = registry();
        let same = r.block_index(other) == r.block_index(self.first);
        of(other).filter(|o| same && o.facing == self.facing).map(|o| o.part)
    }

    /// Whether all of it is there, by what stands in its places (None: nobody knows, and that is
    /// no reason to take it for gone).
    pub fn stands(self, p: P, there: impl Fn(P) -> Option<u16>) -> bool {
        self.all(self.first(p)).enumerate().all(|(part, (at, _))| there(at).is_none_or(|s| self.goes_with(s) == Some(part)))
    }
}

/// Where the block stands that is at `p`: its first place, for one that takes several.
pub fn first(p: P, state: u16) -> P {
    of(state).map_or(p, |w| w.first(p))
}

/// Whether the state is of a block that takes several places, and not its first.
pub fn is_other(state: u16) -> bool {
    of(state).is_some_and(|w| w.part != 0)
}

/// A seat of a block that stands somewhere: where, and which way whoever sits there looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    pub at: [f64; 3],
    pub yaw: f32,
}

/// Where one sits on a block, when its first place is at `first`.
pub fn seats(first: P, state: u16) -> Vec<Seat> {
    let r = registry();
    if !r.is_custom(state) {
        return Vec::new();
    }
    let facing = r.prop(state, "facing").unwrap_or("north");
    let front = match facing {
        "east" => -90.0,
        "south" => 0.0,
        "west" => 90.0,
        _ => 180.0,
    };
    let at = |&[x, y, z, turned]: &[f64; 4]| {
        let by = turned_point([x, y, z], facing);
        Seat { at: std::array::from_fn(|i| first[i] as f64 + by[i]), yaw: crate::game::mob::wrap_degrees(front + turned as f32) }
    };
    custom_of(state).map_or(&[][..], |c| c.seats).iter().map(at).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::{TEST_BENCH, TEST_BIN};

    fn bench(facing: &str, part: &str) -> u16 {
        registry().state(TEST_BENCH, |k| [("facing", facing), ("part", part)].into_iter().find(|p| p.0 == k).map(|p| p.1)).unwrap()
    }

    /// All its places are found from any of them, whichever way it faces.
    #[test]
    fn a_block_knows_all_its_places() {
        let first = [10, 64, -5];
        // To the left of who looks at its front.
        for (facing, side) in [("north", [11, 64, -5]), ("east", [10, 64, -4]), ("south", [9, 64, -5]), ("west", [10, 64, -6])] {
            let above = [side[0], 65, side[2]];
            for (part, at) in [("0", first), ("1", side), ("2", above)] {
                let state = bench(facing, part);
                let w = of(state).unwrap();
                assert_eq!((w.count(), w.first(at)), (3, first), "{facing} {part}");
                let all: Vec<_> = w.all(first).collect();
                assert_eq!(all, [(first, bench(facing, "0")), (side, bench(facing, "1")), (above, bench(facing, "2"))]);
                assert!(w.stands(at, |p| all.iter().find(|(there, _)| *there == p).map(|(_, s)| *s)));
                // What nobody knows is no reason to go, what stands there instead is.
                assert!(w.stands(at, |p| (p == at).then_some(state)));
                assert!(!w.stands(at, |p| Some(if p == above { bench(facing, "1") } else { all.iter().find(|(there, _)| *there == p).unwrap().1 })));
            }
        }
        assert!(of(registry().block(TEST_BIN).unwrap().default).is_none());
        assert!(of(1).is_none());
        assert_eq!(seats([0, 0, 0], bench("east", "2")), [([0.5, 0.5, 0.5], -90.0), ([0.5, 0.5, 1.5], 0.0)].map(|(at, yaw)| Seat { at, yaw }));
    }

    /// Only its first place holds data and grows.
    #[test]
    fn its_first_place_is_the_block() {
        for (part, first) in [("0", true), ("1", false), ("2", false)] {
            let info = registry().info(bench("west", part));
            assert_eq!(info.has(flag::BLOCK_ENTITY), first);
            assert!(info.has(flag::WHOLE));
        }
    }
}
