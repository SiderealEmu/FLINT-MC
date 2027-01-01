//! The biomes of many cells at once, as `RTree::find` gives them one by one.
//!
//! Of the six climate values only the depth changes with the height: temperature, humidity,
//! continents, erosion and weirdness are the same all the way down a column. And the thousands of
//! parameter points of an overworld, vanilla's or a plugin's, have only a handful of different depths
//! between them (on the surface, below it, in caves, at the bottom). So for each of those depths a
//! column looks for its nearest point once, by the other values, and a cell only compares that handful.
//!
//! The points a chunk's columns have to look at are few as well: whatever is further away from all
//! of them than one point is from any is left out first.

use super::biome::{BiomeId, Param, RTree, Space, Span, distance};

/// More different depths than this, and the tree is as good.
const MOST_DEPTHS: usize = 16;

/// Points looked at or passed over together: neighbours in the tree, which are near each other.
const TOGETHER: usize = 16;

/// Squares of climate values up to this can be added up.
const FAR: i64 = 1 << 28;

/// The climate values besides the depth, by their place in a `Space`.
const FLAT: [usize; 5] = [0, 1, 2, 3, 5];
const DEPTH: usize = 4;
const OFFSET: usize = 6;

/// The parameter points of a biome source by their depths.
pub struct Depths(Vec<Group>);

struct Group {
    depth: Span,
    /// Its points in the order in which the tree's search comes upon them: their places in it, and
    /// which they are.
    points: Vec<(u32, u32)>,
    /// The box around each `TOGETHER` of them.
    boxes: Vec<Space>,
}

/// A point near a chunk's columns.
struct Near {
    space: [Span; 5],
    /// The square of its offset's distance.
    offset: i64,
    place: u32,
    id: u32,
}

/// The nearest point of a group to a column.
#[derive(Clone, Copy)]
struct Best {
    /// Without the depth's part.
    distance: i64,
    place: u32,
    id: u32,
}

#[inline]
fn square(s: Span, t: i64) -> i64 {
    let d = Param::from(s).distance(t);
    d.wrapping_mul(d)
}

/// How near a box comes at least, and how far away it is at most, from values between `low` and `high`.
fn reach(s: &Space, low: &[i64; 5], high: &[i64; 5]) -> (i64, i64) {
    let offset = square(s[OFFSET], 0);
    let (mut least, mut most) = (offset, offset);
    for (i, &k) in FLAT.iter().enumerate() {
        let (a, b) = (square(s[k], low[i]), square(s[k], high[i]));
        most += a.max(b);
        // (Between the two it may be nothing at all.)
        let p = Param::from(s[k]);
        if high[i] < p.min || low[i] >= p.max {
            least += a.min(b);
        }
    }
    (least, most)
}

impl Depths {
    /// `order`: the points in the order of the tree. None: they have too many depths.
    pub fn new(points: &[(Space, BiomeId)], order: &[u32]) -> Option<Depths> {
        let mut groups: Vec<Group> = Vec::new();
        for (place, &id) in order.iter().enumerate() {
            let depth = points[id as usize].0[DEPTH];
            let at = match groups.iter().position(|g| g.depth == depth) {
                Some(at) => at,
                None if groups.len() == MOST_DEPTHS => return None,
                None => {
                    groups.push(Group { depth, points: Vec::new(), boxes: Vec::new() });
                    groups.len() - 1
                }
            };
            groups[at].points.push((place as u32, id));
        }
        for g in &mut groups {
            let around = |ids: &[(u32, u32)]| {
                let mut all = points[ids[0].1 as usize].0;
                for (_, id) in &ids[1..] {
                    for (a, s) in all.iter_mut().zip(&points[*id as usize].0) {
                        *a = a.with(*s);
                    }
                }
                all
            };
            g.points.shrink_to_fit();
            g.boxes = g.points.chunks(TOGETHER).map(around).collect();
        }
        Some(Depths(groups))
    }
}

impl Group {
    /// Its points that may be the nearest to some column with values between `low` and `high`.
    fn near(&self, points: &[(Space, BiomeId)], low: &[i64; 5], high: &[i64; 5], out: &mut Vec<Near>) {
        let least: Vec<i64> = self.boxes.iter().map(|b| reach(b, low, high).0).collect();
        let first = (0..least.len()).min_by_key(|&i| least[i]).unwrap();
        let of = |i: usize| self.points[i * TOGETHER..].iter().take(TOGETHER);
        let mut most = of(first).map(|p| reach(&points[p.1 as usize].0, low, high).1).min().unwrap();
        out.clear();
        for (i, least) in least.into_iter().enumerate() {
            if least > most {
                continue;
            }
            for &(place, id) in of(i) {
                let space = &points[id as usize].0;
                let (near, far) = reach(space, low, high);
                if near <= most {
                    most = most.min(far);
                    out.push(Near { space: FLAT.map(|k| space[k]), offset: square(space[OFFSET], 0), place, id });
                }
            }
        }
    }
}

/// Of points at the same distance the search keeps the one it came upon first.
#[inline]
fn nearest(near: &[Near], t: &[i64; 5]) -> Best {
    let mut best = Best { distance: i64::MAX, place: 0, id: 0 };
    for p in near {
        let mut d = p.offset;
        for (s, t) in p.space.iter().zip(t) {
            d += square(*s, *t);
        }
        // (`near` is in the order of the places.)
        if d < best.distance {
            best = Best { distance: d, place: p.place, id: p.id };
        }
    }
    best
}

impl RTree {
    /// The biomes of columns with `heights` cells each. `climates` has the six values, column by
    /// column. `out` gets the first cell of every column, then the second of every column, and so on,
    /// the columns as `columns` has them. `order` has every cell once, as its place in `columns` and
    /// its height: of two biomes that fit equally well, a cell gets the one the cell before it got.
    pub fn find_columns(&self, climates: &[Vec<f32>], columns: &[usize], heights: usize, order: impl Iterator<Item = (usize, usize)> + Clone, out: &mut [BiomeId]) {
        use super::biome::quantize;
        if !self.by_depth(climates, columns, heights, order.clone(), out) {
            let targets = order.clone().map(|(c, y)| std::array::from_fn(|k| quantize(climates[k][columns[c] * heights + y])));
            let mut order = order;
            self.find_each(targets, |b| {
                let (c, y) = order.next().unwrap();
                out[y * columns.len() + c] = b;
            });
        }
    }

    /// `find_columns` by the points' depths. False: this climate is not of that kind.
    fn by_depth(&self, climates: &[Vec<f32>], columns: &[usize], heights: usize, order: impl Iterator<Item = (usize, usize)>, out: &mut [BiomeId]) -> bool {
        use super::biome::quantize;
        let Some(Depths(groups)) = self.depths() else { return false };
        let mut flat: Vec<[i64; 5]> = Vec::with_capacity(columns.len());
        let (mut low, mut high) = ([i64::MAX; 5], [i64::MIN; 5]);
        for &c in columns {
            let mut t = [0; 5];
            for (i, &k) in FLAT.iter().enumerate() {
                let column = &climates[k][c * heights..][..heights];
                if column.iter().any(|v| *v != column[0]) {
                    return false;
                }
                t[i] = quantize(column[0]);
                low[i] = low[i].min(t[i]);
                high[i] = high[i].max(t[i]);
            }
            flat.push(t);
        }
        let depths = &climates[DEPTH];
        let sane = |v: i64| (-FAR..FAR).contains(&v);
        if !low.iter().chain(&high).all(|v| sane(*v)) || !depths.iter().all(|v| sane(quantize(*v))) {
            return false;
        }
        let mut best: Vec<Best> = Vec::with_capacity(columns.len() * groups.len());
        let mut near = Vec::new();
        for g in groups {
            g.near(self.points(), &low, &high, &mut near);
            best.extend(flat.iter().map(|t| nearest(&near, t)));
        }
        let mut last = self.last();
        for (c, y) in order {
            let depth = quantize(depths[columns[c] * heights + y]);
            let (mut least, mut place, mut id) = (i64::MAX, 0, 0);
            for (g, group) in groups.iter().enumerate() {
                let b = &best[g * columns.len() + c];
                let d = b.distance + square(group.depth, depth);
                if d < least || d == least && b.place < place {
                    (least, place, id) = (d, b.place, b.id as usize);
                }
            }
            // Where the last answer is as near, it stays.
            if let Some(l) = last.filter(|l| *l != id) {
                let t = &flat[c];
                if distance(&self.points()[l].0, &[t[0], t[1], t[2], t[3], depth, t[4], 0]) == least {
                    id = l;
                }
            }
            last = Some(id);
            out[y * columns.len() + c] = self.points()[id].1;
        }
        self.set_last(last);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Points at random, with many that are equally near, and columns at random.
    #[test]
    fn columns_get_what_the_tree_finds() {
        let mut r = fastrand::Rng::with_seed(7);
        let (mut by_depth, mut by_tree) = (0, 0);
        for round in 0..400 {
            // (Few different values make many ties.)
            let step = [1i64, 500, 2500, 5000][round % 4];
            let value = |r: &mut fastrand::Rng| r.i64(-10000 / step..=10000 / step) * step;
            let depths: Vec<Param> = (0..r.usize(1..=if round % 10 == 9 { 30 } else { 5 }))
                .map(|_| {
                    let (a, b) = (value(&mut r), value(&mut r));
                    if r.bool() { Param { min: a, max: a } } else { Param { min: a.min(b), max: a.max(b) } }
                })
                .collect();
            let points: Vec<(Space, BiomeId)> = (0..r.usize(1..400))
                .map(|i| {
                    let mut s: [Param; 7] = std::array::from_fn(|_| {
                        let (a, b) = (value(&mut r), value(&mut r));
                        Param { min: a.min(b), max: a.max(b) }
                    });
                    s[DEPTH] = depths[r.usize(..depths.len())];
                    let offset = if r.bool() { 0 } else { r.i64(0..4) * 1000 };
                    s[OFFSET] = Param { min: offset, max: offset };
                    (s.map(Span::from), i as u8)
                })
                .collect();
            let (one, all) = (RTree::new(points.clone()), RTree::new(points));
            for _ in 0..4 {
                let (columns, heights) = (r.usize(1..=16), r.usize(1..=40));
                let mut climates: Vec<Vec<f32>> = vec![Vec::new(); 6];
                let spread = r.i64(1..=10);
                let middle: [i64; 6] = std::array::from_fn(|_| value(&mut r));
                for _ in 0..columns {
                    for (k, v) in climates.iter_mut().enumerate() {
                        let near = middle[k] + value(&mut r) * spread / 10;
                        v.extend((0..heights).map(|y| (near - if k == DEPTH { y as i64 * 500 } else { 0 }) as f32 / 10000.0));
                    }
                }
                // Now and then something else changes with the height as well, or is out of all bounds.
                match r.u32(..12) {
                    0 => climates[r.usize(..6)][0] += 0.25,
                    1 => climates[r.usize(..6)][0] = [f32::NAN, 1e9, -1e30][r.usize(..3)],
                    _ => {}
                }
                let mut places: Vec<usize> = (0..columns).collect();
                r.shuffle(&mut places);
                let mut order: Vec<(usize, usize)> = (0..heights).flat_map(|y| (0..columns).map(move |c| (c, y))).collect();
                r.shuffle(&mut order);
                let mut want = vec![0; columns * heights];
                for &(c, y) in &order {
                    want[y * columns + c] = one.find(std::array::from_fn(|k| super::super::biome::quantize(climates[k][places[c] * heights + y])));
                }
                let mut got = vec![0; columns * heights];
                all.find_columns(&climates, &places, heights, order.iter().copied(), &mut got);
                assert!(got == want, "round {round}");
                let mut again = vec![0; columns * heights];
                *(if all.by_depth(&climates, &places, heights, order.iter().copied(), &mut again) { &mut by_depth } else { &mut by_tree }) += 1;
                // (Both go on from the same last answer.)
                all.set_last(one.last());
            }
        }
        assert!(by_depth > 1000 && by_tree > 100, "{by_depth} {by_tree}");
    }
}
