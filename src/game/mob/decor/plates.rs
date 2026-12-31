//! Which blocks of a moving structure can be drawn together: where the same block lies side by
//! side, a rectangle of them is one plate. A ship's hull is mostly that, and a Bedrock client
//! has far less to do with one thing of thirty blocks than with thirty things
//! (`bedrock::hull`). Java clients have an entity for each block either way.

use std::collections::HashMap;

/// Along which axes blocks go together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Along {
    /// Any two of them.
    Any,
    /// x and z.
    Level,
    /// Either x or z.
    Row,
    /// This one.
    Line(usize),
}

impl Along {
    /// The pairs of axes to try, and how far a plate may go along the second.
    fn ways(self) -> &'static [(usize, usize, usize)] {
        match self {
            Along::Any => &[(0, 1, MOST), (0, 2, MOST), (1, 2, MOST)],
            Along::Level => &[(0, 2, MOST)],
            Along::Row => &[(0, 1, 1), (2, 1, 1)],
            Along::Line(0) => &[(0, 1, 1)],
            Along::Line(1) => &[(1, 0, 1)],
            Along::Line(_) => &[(2, 1, 1)],
        }
    }
}

/// The most blocks a plate goes along an axis.
pub const MOST: usize = 6;

/// A rectangle of the same block, one block thick, or a row.
#[derive(Clone, Debug, PartialEq)]
pub struct Plate {
    /// Its lowest corner, and how far it goes from there.
    pub from: [i32; 3],
    pub size: [u8; 3],
    /// What its blocks have in common.
    pub state: u16,
}

impl Plate {
    /// The places of its blocks, the lowest corner first.
    pub fn cells(&self) -> impl Iterator<Item = [i32; 3]> + use<> {
        let ([x, y, z], [a, b, c]) = (self.from, self.size.map(i32::from));
        (0..a).flat_map(move |i| (0..b).flat_map(move |j| (0..c).map(move |k| [x + i, y + j, z + k])))
    }

    fn blocks(&self) -> usize {
        self.size.iter().map(|&n| n as usize).product()
    }
}

/// Cover all these blocks with plates of the same, the largest first.
pub fn lay(mut left: HashMap<[i32; 3], (u16, Along)>) -> Vec<Plate> {
    let mut cells: Vec<[i32; 3]> = left.keys().copied().collect();
    cells.sort_unstable();
    let mut out = Vec::new();
    // (The largest of all each time would mean to look at everything again for each. So: any of
    // a good size, then any of a smaller one.)
    for least in [24, 12, 6, 3, 1] {
        for &at in &cells {
            let Some(plate) = largest(&left, at).filter(|p| p.blocks() >= least) else { continue };
            plate.cells().for_each(|c| _ = left.remove(&c));
            out.push(plate);
        }
    }
    out
}

/// The largest plate with this place as its lowest corner.
fn largest(left: &HashMap<[i32; 3], (u16, Along)>, at: [i32; 3]) -> Option<Plate> {
    let all @ (state, along) = *left.get(&at)?;
    let mut best = Plate { from: at, size: [1; 3], state };
    for &(u, v, rows) in along.ways() {
        let mut width = MOST;
        for row in 0..rows {
            let there = |n: &usize| {
                let mut c = at;
                (c[u], c[v]) = (c[u] + *n as i32, c[v] + row as i32);
                left.get(&c) == Some(&all)
            };
            width = (0..width).take_while(there).count();
            if width * (row + 1) > best.blocks() {
                best.size = [1; 3];
                (best.size[u], best.size[v]) = (width as u8, row as u8 + 1);
            }
            if width == 0 {
                break;
            }
        }
    }
    Some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every block is in one plate, and a deck and a wall take few of them.
    #[test]
    fn plates_cover_everything_once() {
        let deck = (0..12).flat_map(|x| (0..5).map(move |z| ([x, 0, z], 7u16)));
        let wall = (0..12).flat_map(|x| (1..4).map(move |y| ([x, y, 0], if x == 5 { 9 } else { 7 })));
        let all: HashMap<[i32; 3], u16> = deck.chain(wall).collect();
        let plates = lay(all.iter().map(|(&at, &state)| (at, (state, Along::Any))).collect());
        let mut seen: Vec<([i32; 3], u16)> = plates.iter().flat_map(|p| p.cells().map(|c| (c, p.state))).collect();
        let mut want: Vec<_> = all.into_iter().collect();
        (seen.sort_unstable(), want.sort_unstable());
        assert_eq!(seen, want);
        assert!(plates.len() <= 8, "{plates:?}");
        assert!(plates.iter().all(|p| p.size.contains(&1) && p.size.iter().all(|&n| (1..=MOST as u8).contains(&n))));
        assert!(lay(HashMap::new()).is_empty());
    }

    /// What goes together in rows only is laid in rows.
    #[test]
    fn rows_stay_rows() {
        let field = |along: Along| lay((0..4).flat_map(|x| (0..2).flat_map(move |y| (0..3).map(move |z| ([x, y, z], (7, along))))).collect());
        let sizes = |along: Along| {
            let mut all: Vec<[u8; 3]> = field(along).iter().map(|p| p.size).collect();
            (all.sort_unstable(), all.dedup());
            all
        };
        assert_eq!((sizes(Along::Level), field(Along::Level).len()), (vec![[4, 1, 3]], 2));
        assert_eq!((sizes(Along::Line(0)), sizes(Along::Line(1)), sizes(Along::Line(2))), (vec![[4, 1, 1]], vec![[1, 2, 1]], vec![[1, 1, 3]]));
        assert_eq!(sizes(Along::Row), [[4, 1, 1]]);
    }
}
