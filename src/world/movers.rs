//! Blocks that pistons are moving right now, for what runs into them, stands on them or is
//! inside them: `PistonMovingBlockEntity.getCollisionShape`. The state of such a block
//! (`moving_piston`) has no shape of its own, and the block is between two positions.

use super::*;
use rustc_hash::FxHashMap;

/// Least and greatest corner.
type Box3 = [[f64; 3]; 2];

/// One of them, kept under the position it will end at.
#[derive(Default)]
pub struct Mover {
    /// The direction it goes in, until it is there.
    pub way: Option<u8>,
    /// The base of a piston whose arm comes back: it stays where it is.
    pub still: Vec<Box3>,
    /// The block or arm, as far as it has got.
    pub moving: Vec<Box3>,
    /// A block that holds things up as this one does now: that base, and all that has arrived.
    pub holds: Option<u16>,
}

/// How many blocks there are for each of so many keys: most places are asked about in vain, and
/// this tells without a lock.
struct Count(Box<[AtomicU32; 1024]>);

impl Default for Count {
    fn default() -> Count {
        Count(Box::new([const { AtomicU32::new(0) }; 1024]))
    }
}

impl Count {
    #[inline]
    fn of(&self, [x, y, z]: [i32; 3]) -> &AtomicU32 {
        &self.0[((x & 15) | (z & 15) << 4 | (y & 3) << 8) as usize]
    }
}

/// All of a level's.
#[derive(Default)]
pub struct Movers {
    any: AtomicBool,
    count: Count,
    all: RwLock<All>,
    /// Goes up with every change.
    pub version: AtomicU64,
}

#[derive(Default)]
struct All {
    /// By the chunk section they end in: most boxes that are looked at have none near them, and
    /// that has to be cheap to find out.
    at: FxHashMap<[i32; 3], Vec<([i32; 3], Mover)>>,
    pushing: Option<u8>,
}

fn section(p: [i32; 3]) -> [i32; 3] {
    p.map(|c| c >> 4)
}

impl Movers {
    pub fn put(&self, p: [i32; 3], m: Mover) {
        self.version.fetch_add(1, Ordering::Relaxed);
        let mut all = self.all.write();
        let here = all.at.entry(section(p)).or_default();
        match here.iter_mut().find(|o| o.0 == p) {
            Some(o) => o.1 = m,
            None => {
                here.push((p, m));
                self.count.of(p).fetch_add(1, Ordering::Relaxed);
            }
        }
        self.any.store(true, Ordering::Relaxed);
    }

    pub fn remove(&self, p: [i32; 3]) {
        if self.any.load(Ordering::Relaxed) {
            self.version.fetch_add(1, Ordering::Relaxed);
            let mut all = self.all.write();
            if let Some(here) = all.at.get_mut(&section(p)) {
                let had = here.len();
                here.retain(|o| o.0 != p);
                self.count.of(p).fetch_sub((had - here.len()) as u32, Ordering::Relaxed);
                if here.is_empty() {
                    all.at.remove(&section(p));
                }
            }
            self.any.store(!all.at.is_empty(), Ordering::Relaxed);
        }
    }

    /// Give those away for which `to` names somebody else.
    pub fn hand_over(&self, to: impl Fn([i32; 3]) -> Option<usize>, mut give: impl FnMut(usize, [i32; 3], Mover)) {
        if !self.any.load(Ordering::Relaxed) {
            return;
        }
        let gone: Vec<_> = self.all.read().at.values().flatten().filter_map(|(p, _)| Some((to(*p)?, *p))).collect();
        for (to, p) in gone {
            let m = {
                let mut all = self.all.write();
                let here = all.at.get_mut(&section(p)).expect("it is there");
                let i = here.iter().position(|o| o.0 == p).expect("it is there");
                std::mem::take(&mut here[i].1)
            };
            self.remove(p);
            give(to, p, m);
        }
    }

    /// `PistonMovingBlockEntity.NOCLIP`: something is being pushed this way, and what goes the
    /// same way does not stop it.
    pub fn push(&self, way: Option<u8>) {
        self.version.fetch_add(1, Ordering::Relaxed);
        self.all.write().pushing = way;
    }

    /// Calls `f` with the position and the boxes of every one that `BlockCollisions` looks at for
    /// a box: up to a block outside of it, but not at the corners. (Mostly there is none in the
    /// whole level: this is a single load then.)
    #[inline]
    pub fn near(&self, min: [f64; 3], max: [f64; 3], f: impl FnMut([i32; 3], [f64; 3], [f64; 3])) {
        if self.any.load(Ordering::Relaxed) {
            self.look(min, max, f);
        }
    }

    /// `Mover::holds` of the one that will be at `p`.
    #[inline]
    pub fn holds(&self, p: [i32; 3]) -> Option<u16> {
        if self.count.of(p).load(Ordering::Relaxed) == 0 {
            return None;
        }
        self.all.read().at.get(&section(p))?.iter().find(|o| o.0 == p)?.1.holds
    }

    /// The boxes of the one that will be at `p`, seen from there, as registry shapes are. (All of
    /// them are sixteenths, which floats hold exactly.)
    #[inline]
    pub fn boxes_at(&self, p: [i32; 3]) -> Vec<[f32; 6]> {
        if self.count.of(p).load(Ordering::Relaxed) == 0 {
            return Vec::new();
        }
        let all = self.all.read();
        let Some((_, m)) = all.at.get(&section(p)).and_then(|here| here.iter().find(|o| o.0 == p)) else { return Vec::new() };
        m.still.iter().chain(&m.moving).map(|b| std::array::from_fn(|i| (b[i / 3][i % 3] - p[i % 3] as f64) as f32)).collect()
    }

    #[cold]
    fn look(&self, min: [f64; 3], max: [f64; 3], mut f: impl FnMut([i32; 3], [f64; 3], [f64; 3])) {
        let lo = min.map(|c| (c - 1.0e-7).floor() as i32 - 1);
        let hi = max.map(|c| (c + 1.0e-7).floor() as i32 + 1);
        let all = self.all.read();
        let ([x0, y0, z0], [x1, y1, z1]) = (section(lo), section(hi));
        for s in (x0..=x1).flat_map(|x| (y0..=y1).flat_map(move |y| (z0..=z1).map(move |z| [x, y, z]))) {
            for (p, m) in all.at.get(&s).into_iter().flatten() {
                let corner = (0..3).all(|a| p[a] == lo[a] || p[a] == hi[a]);
                if corner || (0..3).any(|a| p[a] < lo[a] || p[a] > hi[a]) {
                    continue;
                }
                let through = m.way.is_some() && m.way == all.pushing;
                m.still.iter().chain(m.moving.iter().filter(|_| !through)).for_each(|b| f(*p, b[0], b[1]));
            }
        }
    }
}
