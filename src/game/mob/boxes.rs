//! The boxes of those who stand in one column of 16 x 16 blocks, eight side by side.
//!
//! In a crowd every mob asks in every tick who touches it, and hundreds share its column. So the
//! boxes lie here in single precision, a little too large rather than too small, and eight are
//! compared at once: whoever is left is looked at exactly. The order is the caller's.

use crate::game::physics::Aabb;

const N: usize = 8;

#[derive(Clone)]
#[repr(align(32))]
struct Row {
    low: [[f32; N]; 3],
    high: [[f32; N]; 3],
    who: [u32; N],
    ty: [u16; N],
}

/// Touches nobody.
const EMPTY: Row = Row { low: [[f32::INFINITY; N]; 3], high: [[f32::NEG_INFINITY; N]; 3], who: [0; N], ty: [0; N] };

/// By the corner of the column (`(x, z)` in columns), so that far from the middle of the world the small
/// numbers are as good.
fn near(a: &Aabb, cell: (i32, i32)) -> ([f32; 3], [f32; 3]) {
    let from = [cell.0 as f64 * 16.0, 0.0, cell.1 as f64 * 16.0];
    let (mut low, mut high) = ([0.0; 3], [0.0; 3]);
    for i in 0..3 {
        low[i] = ((a.min[i] - from[i]) as f32).next_down();
        high[i] = ((a.max[i] - from[i]) as f32).next_up();
    }
    (low, high)
}

#[derive(Clone, Default)]
pub struct Boxes {
    rows: Vec<Row>,
    len: usize,
    /// Which types there are, and how many of each.
    types: Vec<(u16, u32)>,
}

impl Boxes {
    /// At the end of the list.
    pub fn push(&mut self, who: u32, ty: u16, bb: &Aabb, cell: (i32, i32)) {
        if self.len == self.rows.len() * N {
            self.rows.push(EMPTY);
        }
        self.len += 1;
        self.set(self.len - 1, who, ty, bb, cell);
        self.comes(ty);
    }

    fn comes(&mut self, ty: u16) {
        match self.types.iter_mut().find(|t| t.0 == ty) {
            Some(t) => t.1 += 1,
            None => self.types.push((ty, 1)),
        }
    }

    fn goes(&mut self, ty: u16) {
        if let Some(i) = self.types.iter().position(|t| t.0 == ty) {
            self.types[i].1 -= 1;
            if self.types[i].1 == 0 {
                self.types.swap_remove(i);
            }
        }
    }

    /// Whether there is anybody of a type that `want` lets pass.
    #[inline]
    pub fn has(&self, want: impl Fn(u16) -> bool) -> bool {
        self.types.iter().any(|t| want(t.0))
    }

    fn set(&mut self, at: usize, who: u32, ty: u16, bb: &Aabb, cell: (i32, i32)) {
        let (low, high) = near(bb, cell);
        let (row, i) = (&mut self.rows[at / N], at % N);
        for a in 0..3 {
            (row.low[a][i], row.high[a][i]) = (low[a], high[a]);
        }
        (row.who[i], row.ty[i]) = (who, ty);
    }

    fn who(&self, at: usize) -> u32 {
        self.rows[at / N].who[at % N]
    }

    /// Where `who` is in a list by rising numbers, or would be.
    fn find(&self, who: u32) -> Result<usize, usize> {
        let (mut low, mut high) = (0, self.len);
        while low < high {
            let mid = (low + high) / 2;
            if self.who(mid) < who { low = mid + 1 } else { high = mid }
        }
        if low < self.len && self.who(low) == who { Ok(low) } else { Err(low) }
    }

    fn copy(&mut self, from: usize, to: usize) {
        let row = &self.rows[from / N];
        let i = from % N;
        let (low, high, who, ty) = (row.low.map(|l| l[i]), row.high.map(|h| h[i]), row.who[i], row.ty[i]);
        let (row, i) = (&mut self.rows[to / N], to % N);
        for a in 0..3 {
            (row.low[a][i], row.high[a][i]) = (low[a], high[a]);
        }
        (row.who[i], row.ty[i]) = (who, ty);
    }

    /// Into a list by rising numbers, or its box anew.
    pub fn put(&mut self, who: u32, ty: u16, bb: &Aabb, cell: (i32, i32)) {
        let at = match self.find(who) {
            Ok(at) => {
                let was = self.rows[at / N].ty[at % N];
                if was != ty {
                    self.goes(was);
                    self.comes(ty);
                }
                at
            }
            Err(at) => {
                self.push(who, ty, bb, cell);
                (at..self.len - 1).rev().for_each(|i| self.copy(i, i + 1));
                at
            }
        };
        self.set(at, who, ty, bb, cell);
    }

    /// Out of a list by rising numbers.
    pub fn take_out(&mut self, who: u32) {
        let Ok(at) = self.find(who) else { return };
        self.goes(self.rows[at / N].ty[at % N]);
        (at..self.len - 1).for_each(|i| self.copy(i + 1, i));
        self.len -= 1;
        let (row, i) = (&mut self.rows[self.len / N], self.len % N);
        for a in 0..3 {
            (row.low[a][i], row.high[a][i]) = (f32::INFINITY, f32::NEG_INFINITY);
        }
        if i == 0 {
            self.rows.pop();
        }
    }

    #[cfg(test)]
    pub fn all(&self) -> Vec<u32> {
        (0..self.len).map(|i| self.who(i)).collect()
    }

    /// Those whose boxes may touch an area, and their types, in the order of the list.
    #[inline]
    pub fn touching(&self, area: &Aabb, cell: (i32, i32)) -> Touching<'_> {
        let (low, high) = near(area, cell);
        Touching { rows: self.rows.iter(), row: &EMPTY, hits: 0, low, high }
    }
}

pub struct Touching<'a> {
    rows: std::slice::Iter<'a, Row>,
    row: &'a Row,
    hits: u32,
    low: [f32; 3],
    high: [f32; 3],
}

impl Touching<'_> {
    #[inline]
    fn compare(&self, row: &Row) -> u32 {
        #[cfg(target_arch = "x86_64")]
        // SAFETY: SSE is part of every x86-64.
        unsafe {
            use std::arch::x86_64::*;
            let half = |from: usize| {
                let mut all = _mm_castsi128_ps(_mm_set1_epi32(-1));
                for a in 0..3 {
                    let low = _mm_loadu_ps(row.low[a].as_ptr().add(from));
                    let high = _mm_loadu_ps(row.high[a].as_ptr().add(from));
                    all = _mm_and_ps(all, _mm_and_ps(_mm_cmplt_ps(low, _mm_set1_ps(self.high[a])), _mm_cmpgt_ps(high, _mm_set1_ps(self.low[a]))));
                }
                _mm_movemask_ps(all) as u32
            };
            half(0) | half(4) << 4
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            let mut hit = [1u32; N];
            for a in 0..3 {
                for i in 0..N {
                    hit[i] &= (row.low[a][i] < self.high[a]) as u32 & (row.high[a][i] > self.low[a]) as u32;
                }
            }
            (0..N).fold(0, |bits, i| bits | hit[i] << i)
        }
    }
}

impl Iterator for Touching<'_> {
    type Item = (u32, u16);
    #[inline]
    fn next(&mut self) -> Option<(u32, u16)> {
        while self.hits == 0 {
            self.row = self.rows.next()?;
            self.hits = self.compare(self.row);
        }
        let i = self.hits.trailing_zeros() as usize;
        self.hits &= self.hits - 1;
        Some((self.row.who[i], self.row.ty[i]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_finds_all_who_touch_in_their_order() {
        let mut rng = fastrand::Rng::with_seed(3);
        let cell = (-1_800_000, 1_700_001);
        for round in 0..200 {
            let mut boxes = Boxes::default();
            let mut all = std::collections::BTreeMap::new();
            let one = |rng: &mut fastrand::Rng| {
                let at = [cell.0 as f64 * 16.0 + rng.f64() * 16.0, rng.f64() * 20.0 - 60.0, cell.1 as f64 * 16.0 + rng.f64() * 16.0];
                Aabb::at(at, 0.3 + rng.f64() * 2.0, 0.3 + rng.f64() * 2.0)
            };
            for _ in 0..rng.usize(..120) {
                let who = rng.u32(..60);
                if rng.u32(..4) == 0 {
                    boxes.take_out(who);
                    all.remove(&who);
                } else {
                    let bb = one(&mut rng);
                    boxes.put(who, (who % 5) as u16, &bb, cell);
                    all.insert(who, bb);
                }
            }
            let there: std::collections::BTreeSet<_> = all.keys().map(|w| w % 5).collect();
            (0..5).for_each(|ty| assert_eq!(boxes.has(|t| t == ty), there.contains(&(ty as u32))));
            assert_eq!(boxes.all(), all.keys().copied().collect::<Vec<_>>(), "round {round}");
            for _ in 0..50 {
                let area = one(&mut rng).inflate(rng.f64(), 0.0, rng.f64());
                let found: Vec<_> = boxes.touching(&area, cell).filter(|(w, _)| all[w].intersects(&area)).collect();
                let want: Vec<_> = all.iter().filter(|(_, b)| b.intersects(&area)).map(|(w, _)| (*w, (*w % 5) as u16)).collect();
                assert_eq!(found, want);
            }
        }
    }
}
