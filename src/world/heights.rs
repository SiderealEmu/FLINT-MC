//! A chunk's height maps: how high each of its 256 columns reaches, in four ways of counting.
//!
//! As vanilla has them in memory they are 2 KB, and there are hundreds of chunks around each
//! player. But the ground within a chunk is seldom more than a few blocks up or down, and the
//! four mostly say the same: plants, leaves and water are what they differ by. So those of a
//! chunk nobody has built in for a while are one map of bytes, counted from the lowest column,
//! and for the others how far below it they are, in half a byte if that will do.

use super::bricks::Bricks;

/// `chunk::HM_WORLD_SURFACE`: it counts every block that is not air, so no other is above it.
const TOP: usize = super::chunk::HM_WORLD_SURFACE;

pub type Plain = [[u16; 256]; 4];

#[derive(Clone)]
pub enum Heights {
    Plain(Box<Plain>),
    /// First where to find each map (`HEAD` bytes), then the maps: bytes, two to a number, in the
    /// yard where the chunk's cubes are.
    Small(Bricks),
}

/// The lowest height, and for each map where it starts, two bytes each.
const HEAD: usize = 10;
/// Added to a map's start: it has half a byte for each column.
const HALVES: u16 = 1 << 15;

/// Byte `at` of small maps.
#[inline]
fn byte(all: &[u16], at: usize) -> u8 {
    (all[at / 2] >> (at % 2 * 8)) as u8
}

/// None if a column is higher than bytes can say, or a map is not what it should be.
fn shrink(h: &Plain) -> Option<Vec<u8>> {
    let low = *h.iter().flatten().min()?;
    let mut out = vec![0; HEAD];
    out.extend_from_slice(&[0; 256]);
    out[..2].copy_from_slice(&low.to_le_bytes());
    for (to, &v) in out[HEAD..].iter_mut().zip(&h[TOP]) {
        *to = u8::try_from(v - low).ok()?;
    }
    for (kind, map) in h.iter().enumerate() {
        let mut start = HEAD as u16;
        if kind != TOP {
            let (mut below, mut most) = ([0u8; 256], 0);
            for (b, (&top, &v)) in below.iter_mut().zip(h[TOP].iter().zip(map)) {
                *b = top.checked_sub(v)? as u8;
                most = most.max(*b);
            }
            start = match most {
                0 => 0,
                1..16 => out.len() as u16 | HALVES,
                _ => out.len() as u16,
            };
            match most {
                0 => {}
                1..16 => out.extend(below.as_chunks::<2>().0.iter().map(|b| b[0] | b[1] << 4)),
                _ => out.extend(below),
            }
        }
        out[2 + kind * 2..][..2].copy_from_slice(&start.to_le_bytes());
    }
    Some(out)
}

#[inline]
fn small(all: &[u16], kind: usize, col: usize) -> u16 {
    let top = all[0] + byte(all, HEAD + col) as u16;
    if kind == TOP {
        return top;
    }
    let start = all[1 + kind];
    top - match start {
        0 => 0,
        HALVES.. => (byte(all, (start - HALVES) as usize + col / 2) >> (col % 2 * 4) & 15) as u16,
        _ => byte(all, start as usize + col) as u16,
    }
}

impl Heights {
    pub fn new() -> Heights {
        Heights::Plain(Box::new([[0; 256]; 4]))
    }

    #[inline]
    pub fn get(&self, kind: usize, col: usize) -> u16 {
        match self {
            Heights::Plain(h) => h[kind][col],
            Heights::Small(b) => small(b.raw(), kind, col),
        }
    }

    /// All columns of one map.
    pub fn of(&self, kind: usize) -> [u16; 256] {
        match self {
            Heights::Plain(h) => h[kind],
            Heights::Small(b) => std::array::from_fn(|col| small(b.raw(), kind, col)),
        }
    }

    /// The maps, to write to.
    pub fn plain(&mut self) -> &mut Plain {
        if let Heights::Small(_) = self {
            *self = Heights::Plain(Box::new(std::array::from_fn(|kind| self.of(kind))));
        }
        match self {
            Heights::Plain(h) => h,
            Heights::Small(_) => unreachable!("laid out to be written to"),
        }
    }

    pub fn small(&self) -> Option<&Bricks> {
        match self {
            Heights::Plain(_) => None,
            Heights::Small(b) => Some(b),
        }
    }

    /// Writes plain ones as they will lie in the yard (`Chunk::settle`), if they can be made small.
    pub fn lay(&self, out: &mut Vec<u16>) {
        if let Heights::Plain(h) = self
            && let Some(bytes) = shrink(h)
        {
            out.extend(bytes.as_chunks().0.iter().map(|b| u16::from_le_bytes(*b)));
        }
    }

}

/// Two are the same if they say the same.
impl PartialEq for Heights {
    fn eq(&self, o: &Heights) -> bool {
        (0..4).all(|kind| self.of(kind) == o.of(kind))
    }
}

impl std::fmt::Debug for Heights {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries((0..4).map(|kind| self.of(kind))).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::super::bricks::Yard;
    use super::*;

    /// As `Chunk::settle` does it.
    fn settle(h: &mut Heights) {
        let mut out = Vec::new();
        h.lay(&mut out);
        if !out.is_empty() {
            *h = Heights::Small(Yard::new(Yard::room(out.len())).put(out.into_iter()));
        }
    }

    /// Settled they say what they did, on any ground; what bytes cannot say stays as it is.
    #[test]
    fn small_heights_say_the_same() {
        let mut rng = fastrand::Rng::with_seed(5);
        let mut small = [0; 2];
        for round in 0..400 {
            let (up, deep) = (rng.u16(1..400), [1, 2, 16, 17, 300][round % 5]);
            let ground = rng.u16(..300);
            let top: [u16; 256] = std::array::from_fn(|_| ground + rng.u16(..up));
            let plain: Plain = std::array::from_fn(|kind| {
                std::array::from_fn(|col| if kind == TOP { top[col] } else { top[col].saturating_sub(rng.u16(..deep)) })
            });
            let was = Heights::Plain(Box::new(plain));
            let mut h = was.clone();
            settle(&mut h);
            small[matches!(h, Heights::Small(_)) as usize] += 1;
            {
                assert!((0..4).all(|k| h.of(k) == plain[k] && (0..256).all(|c| h.get(k, c) == plain[k][c])), "round {round}");
            }
            let (kind, col, v) = (rng.usize(..4), rng.usize(..256), rng.u16(..380));
            h.plain()[kind][col] = v;
            assert_eq!(h.get(kind, col), v);
            assert!((0..256).all(|c| c == col || h.get(kind, c) == plain[kind][c]));
        }
        assert!(small.iter().all(|&n| n > 60), "{small:?}");
        // A map above the surface is not one of a chunk's: kept all the same.
        let mut odd = Heights::new();
        odd.plain()[(TOP + 1) % 4][7] = 9;
        settle(&mut odd);
        assert_eq!(odd.get((TOP + 1) % 4, 7), 9);
        let mut flat = Heights::new();
        settle(&mut flat);
        assert!(matches!(&flat, Heights::Small(b) if b.size() == HEAD + 256));
    }
}
