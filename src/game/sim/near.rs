//! Which chunks are near players, without asking every player about every chunk.
//!
//! Natural spawning, random ticks and mobs all ask "is a player within N chunks of here?"
//! many thousands of times a tick. Answering by going through the players costs players x
//! chunks. A `ChunkSet` answers it with one lookup: chunks are kept as 8x8 tiles of one bit
//! each, so the square around a player is a handful of `or`s, players who stand together cost
//! nothing extra, and counting the chunks around everyone is a few popcounts. It is cheap
//! enough to build anew whenever it is needed, so nothing has to be kept up to date.
//!
//! `Nearby` does the same for distances: players sorted into the same tiles, so that only
//! those in the 3x3 tiles around a spot are looked at.

use rustc_hash::FxHashMap;

/// A set of chunk positions: a bit per chunk, 64 chunks to a tile.
#[derive(Default, Clone)]
pub(super) struct ChunkSet {
    tiles: FxHashMap<(i32, i32), u64>,
}

/// The bits of coordinates `lo..=hi` that fall into tile `t`, as an 8 bit row.
#[inline]
fn row(t: i32, lo: i32, hi: i32) -> u64 {
    let (a, b) = ((lo - t * 8).max(0), (hi - t * 8).min(7));
    if a > b { 0 } else { (0xFF >> (7 - (b - a))) << a }
}

impl ChunkSet {
    /// Every chunk within `r` chunks (a square) of one of the centres.
    pub fn around(centers: impl IntoIterator<Item = (i32, i32)>, r: i32) -> ChunkSet {
        let mut s = ChunkSet::default();
        if r < 0 {
            return s;
        }
        // Players in one chunk have the same square.
        let mut centers: Vec<(i32, i32)> = centers.into_iter().collect();
        centers.sort_unstable();
        centers.dedup();
        for (x, z) in centers {
            s.add_square(x, z, r);
        }
        s
    }

    fn add_square(&mut self, x: i32, z: i32, r: i32) {
        // Far out (a teleport to the edge of the numbers) nothing may wrap.
        let (x0, x1) = (x.saturating_sub(r), x.saturating_add(r));
        let (z0, z1) = (z.saturating_sub(r), z.saturating_add(r));
        for tz in z0 >> 3..=z1 >> 3 {
            let rows = row(tz, z0, z1);
            // One 0/1 byte per row, times the row's column bits.
            let spread = (0..8).fold(0u64, |m, i| m | ((rows >> i) & 1) << (i * 8));
            for tx in x0 >> 3..=x1 >> 3 {
                *self.tiles.entry((tx, tz)).or_insert(0) |= spread * row(tx, x0, x1);
            }
        }
    }

    #[inline]
    fn bit(c: (i32, i32)) -> ((i32, i32), u64) {
        ((c.0 >> 3, c.1 >> 3), 1 << ((c.1 & 7) * 8 + (c.0 & 7)))
    }

    #[inline]
    pub fn insert(&mut self, c: (i32, i32)) {
        let (t, b) = Self::bit(c);
        *self.tiles.entry(t).or_insert(0) |= b;
    }

    #[inline]
    pub fn contains(&self, c: (i32, i32)) -> bool {
        let (t, b) = Self::bit(c);
        self.tiles.get(&t).is_some_and(|m| m & b != 0)
    }

    /// Whether `c` and its eight neighbours are all in the set.
    pub fn contains_with_neighbours(&self, c: (i32, i32)) -> bool {
        if (1..7).contains(&(c.0 & 7)) && (1..7).contains(&(c.1 & 7)) {
            let m = 0x07_0707u64 << (((c.1 & 7) - 1) * 8 + (c.0 & 7) - 1);
            return self.tiles.get(&(c.0 >> 3, c.1 >> 3)).is_some_and(|t| t & m == m);
        }
        (-1..=1).all(|dz| (-1..=1).all(|dx| self.contains((c.0 + dx, c.1 + dz))))
    }

    pub fn len(&self) -> usize {
        self.tiles.values().map(|m| m.count_ones() as usize).sum()
    }

    /// The chunks, in no order that means anything.
    pub fn iter(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.tiles.iter().flat_map(|(&(tx, tz), &m)| {
            let mut m = m;
            std::iter::from_fn(move || {
                if m == 0 {
                    return None;
                }
                let i = m.trailing_zeros() as i32;
                m &= m - 1;
                Some((tx * 8 + (i & 7), tz * 8 + (i >> 3)))
            })
        })
    }
}

impl FromIterator<(i32, i32)> for ChunkSet {
    fn from_iter<I: IntoIterator<Item = (i32, i32)>>(it: I) -> ChunkSet {
        let mut s = ChunkSet::default();
        for c in it {
            s.insert(c);
        }
        s
    }
}

/// Points (players) by the 8x8 chunk tile they are in.
pub(super) struct Nearby {
    pub all: Vec<[f64; 3]>,
    tiles: FxHashMap<(i32, i32), Vec<u32>>,
}

/// Whoever is not in the 3x3 tiles around a spot is at least this far from it (a whole tile
/// of 8 chunks lies between).
const SURE: f64 = 128.0;

fn tile_of(p: [f64; 3]) -> (i32, i32) {
    ((p[0].floor() as i32) >> 7, (p[2].floor() as i32) >> 7)
}

#[inline]
pub(super) fn dist_sqr(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

impl Nearby {
    pub fn new(all: Vec<[f64; 3]>) -> Nearby {
        let mut tiles: FxHashMap<(i32, i32), Vec<u32>> = FxHashMap::default();
        for (i, &p) in all.iter().enumerate() {
            tiles.entry(tile_of(p)).or_default().push(i as u32);
        }
        Nearby { all, tiles }
    }

    /// Everyone whose chunk is within 8 of chunk `c`, and some a little farther.
    #[inline]
    pub fn by_chunk(&self, c: (i32, i32)) -> impl Iterator<Item = usize> + '_ {
        let (tx, tz) = (c.0 >> 3, c.1 >> 3);
        (-1..=1).flat_map(move |dz| (-1..=1).map(move |dx| (tx + dx, tz + dz))).filter_map(|t| self.tiles.get(&t)).flatten().map(|&i| i as usize)
    }

    /// The square of the distance to the nearest point (None: there is none at all).
    pub fn nearest_sqr(&self, p: [f64; 3]) -> Option<f64> {
        let c = ((p[0].floor() as i32) >> 4, (p[2].floor() as i32) >> 4);
        let near = self.by_chunk(c).map(|i| dist_sqr(self.all[i], p)).fold(f64::INFINITY, f64::min);
        if near <= SURE * SURE {
            return Some(near);
        }
        // Someone farther off may still be nearer than those far above or below.
        self.all.iter().map(|&q| dist_sqr(q, p)).min_by(|a, b| a.total_cmp(b))
    }
}

/// The nearest point for a walk of spots that stay close to where it began: the distance from
/// the start bounds the distance from every spot, so most questions need no search.
pub(super) struct NearestFrom<'a> {
    of: &'a Nearby,
    start: [f64; 3],
    /// Distance from `start`; None when there is nobody.
    dist: Option<f64>,
}

/// Room for rounding in the bounds.
const SLACK: f64 = 0.01;

impl<'a> NearestFrom<'a> {
    pub fn new(of: &'a Nearby, start: [f64; 3]) -> Self {
        NearestFrom { of, start, dist: of.nearest_sqr(start).map(f64::sqrt) }
    }

    pub fn nobody(&self) -> bool {
        self.dist.is_none()
    }

    pub fn exact_sqr(&self, p: [f64; 3]) -> f64 {
        self.of.nearest_sqr(p).unwrap_or(f64::INFINITY)
    }

    /// Whether the nearest one is more than `d` from `p` (`distance squared > d * d`).
    pub fn beyond(&self, p: [f64; 3], d: f64) -> bool {
        let Some(from_start) = self.dist else { return true };
        let moved = dist_sqr(self.start, p).sqrt();
        // Huge coordinates round more than the slack allows for.
        let safe = p[0].abs().max(p[2].abs()) < 1.0e8;
        if safe && from_start - moved - SLACK > d {
            return true;
        }
        if safe && from_start + moved + SLACK < d {
            return false;
        }
        self.exact_sqr(p) > d * d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_sets_hold_the_squares_around_their_centres() {
        let mut r = fastrand::Rng::with_seed(7);
        for _ in 0..200 {
            let far = if r.bool() { 1_870_000 } else { 0 };
            let centers: Vec<(i32, i32)> = (0..r.usize(0..6)).map(|_| (far + r.i32(-20..20), -far + r.i32(-20..20))).collect();
            let radius = r.i32(-1..13);
            let set = ChunkSet::around(centers.iter().copied(), radius);
            let mut want = Vec::new();
            for x in far - 40..far + 40 {
                for z in -far - 40..-far + 40 {
                    let inside = |x: i32, z: i32| centers.iter().any(|c| (c.0 - x).abs() <= radius && (c.1 - z).abs() <= radius);
                    assert_eq!(set.contains((x, z)), inside(x, z), "{x} {z} {radius} {centers:?}");
                    let all = (-1..=1).all(|dx| (-1..=1).all(|dz| inside(x + dx, z + dz)));
                    assert_eq!(set.contains_with_neighbours((x, z)), all, "{x} {z} {radius} {centers:?}");
                    if inside(x, z) {
                        want.push((x, z));
                    }
                }
            }
            assert_eq!(set.len(), want.len());
            let mut got: Vec<_> = set.iter().collect();
            got.sort_unstable();
            assert_eq!(got, want);
            assert_eq!(want.into_iter().collect::<ChunkSet>().len(), set.len());
        }
    }

    #[test]
    fn the_nearest_player_is_the_one_a_full_search_finds() {
        let mut r = fastrand::Rng::with_seed(8);
        for round in 0..300 {
            let spread = [20.0, 200.0, 2000.0][round % 3];
            let mut at = |s: f64| [(r.f64() - 0.5) * s, r.f64() * 380.0 - 64.0, (r.f64() - 0.5) * s];
            let players: Vec<[f64; 3]> = (0..round % 40).map(|_| at(spread)).collect();
            let start = at(spread);
            let spots: Vec<[f64; 3]> = (0..20).map(|_| at(60.0)).map(|d| [start[0] + d[0], start[1], start[2] + d[2]]).collect();
            let near = Nearby::new(players.clone());
            let from = NearestFrom::new(&near, start);
            assert_eq!(from.nobody(), players.is_empty());
            for p in spots {
                let want = players.iter().map(|&q| dist_sqr(q, p)).min_by(|a, b| a.total_cmp(b));
                assert_eq!(near.nearest_sqr(p), want);
                for d in [24.0, 64.0, 128.0] {
                    assert_eq!(from.beyond(p, d), want.is_none_or(|w| w > d * d));
                }
                let c = ((p[0].floor() as i32) >> 4, (p[2].floor() as i32) >> 4);
                let by: Vec<usize> = near.by_chunk(c).collect();
                for (i, q) in players.iter().enumerate() {
                    let qc = ((q[0].floor() as i32) >> 4, (q[2].floor() as i32) >> 4);
                    if (qc.0 - c.0).abs() <= 8 && (qc.1 - c.1).abs() <= 8 {
                        assert_eq!(by.iter().filter(|&&j| j == i).count(), 1);
                    }
                }
            }
        }
    }
}
