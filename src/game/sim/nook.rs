//! What there is right around a player, asked once and kept while nothing changes there.
//!
//! In every tick the world asks many things of the few blocks a player is in: is there water, a wall
//! around the eyes, something to climb, to burn in, to bump into, room to stand up? Nearly always the
//! answer is that there is nothing at all, but each question went to the chunk for it, block by block.
//! A `Nook` is a bit for each block of a small box around the player, so that they are answered
//! without looking at the chunk, until it changes or the player has walked on. What it doesn't know
//! is looked up as ever.

use super::*;
use crate::data::blocks::flag;
use crate::game::mob::view::HM_WORLD_SURFACE;
use crate::game::physics::Whole;

/// Blocks along each side, and up.
const WIDE: i32 = 4;
const HIGH: i32 = 8;
/// How far from the middle of it a player may be, and how far above its floor: high up, since who falls
/// goes up to four blocks in a tick.
const ASIDE: f64 = 1.25;
const UP: std::ops::RangeInclusive<i32> = 2..=5;

#[derive(Clone, Copy, Debug)]
pub struct Nook {
    /// Its lowest corner.
    at: [i32; 3],
    dim: Dim,
    /// It is as the world was after this change (`World::edits_begun`; None: nothing is known).
    known: Option<u64>,
    /// A bit for each block (x, then z, then y): air.
    air: u128,
    /// Nothing to bump into, no fluid, nothing to climb.
    open: u128,
    /// Nothing of it is higher than one block.
    low: u128,
}

impl Default for Nook {
    fn default() -> Self {
        Nook { at: [0; 3], dim: Dim::default(), known: None, air: 0, open: 0, low: 0 }
    }
}

impl Nook {
    fn suits(&self, dim: Dim, pos: [f64; 3]) -> bool {
        let aside = |a: usize| (pos[a] - (self.at[a] + WIDE / 2) as f64).abs() <= ASIDE;
        self.dim == dim && aside(0) && aside(2) && UP.contains(&(pos[1].below() - self.at[1]))
    }

    /// The bits of the blocks from `lo` to `hi`; None: some of them are not in it.
    fn bits(&self, lo: [i32; 3], hi: [i32; 3]) -> Option<u128> {
        let l: [i32; 3] = std::array::from_fn(|a| lo[a].wrapping_sub(self.at[a]));
        let h: [i32; 3] = std::array::from_fn(|a| hi[a].wrapping_sub(self.at[a]));
        let within = |a: usize, n: i32| 0 <= l[a] && l[a] <= h[a] && h[a] < n;
        if self.known.is_none() || !(within(0, WIDE) && within(1, HIGH) && within(2, WIDE)) {
            return None;
        }
        let row = (1u128 << (h[0] - l[0] + 1)) - 1 << l[0];
        let floor = (l[2]..=h[2]).fold(0, |f, z| f | row << (z * WIDE));
        Some((l[1]..=h[1]).fold(0, |all, y| all | floor << (y * WIDE * WIDE)))
    }

    /// Whether it is known that there is nothing but air from `lo` to `hi`.
    #[inline]
    pub fn is_air(&self, lo: [i32; 3], hi: [i32; 3]) -> bool {
        self.bits(lo, hi).is_some_and(|b| self.air & b == b)
    }

    /// Whether it is known that there is nothing to feel there: nothing solid, no fluid, nothing to
    /// climb. (Fire, grass and portals are not felt here.)
    #[inline]
    pub fn is_open(&self, lo: [i32; 3], hi: [i32; 3]) -> bool {
        self.bits(lo, hi).is_some_and(|b| self.open & b == b)
    }

    /// Whether it is known that no block can be bumped into in `area`: neither those it reaches nor
    /// those below, of which some are higher than they are wide (`view::cells_of`).
    pub fn no_walls(&self, area: &Aabb) -> bool {
        let (lo, hi) = (area.min.map(Whole::below), area.max.map(|v| v.above().saturating_sub(1)));
        let floor = lo[1].saturating_sub(1);
        self.is_open(lo, hi) && self.bits([lo[0], floor, lo[2]], [hi[0], floor, hi[2]]).is_some_and(|b| self.low & b == b)
    }
}

/// What a block is to a `Nook`: `open` and `low` (what may be climbed is for tags to say).
fn kind(state: u16) -> (bool, bool) {
    static KINDS: std::sync::OnceLock<Vec<(bool, bool)>> = std::sync::OnceLock::new();
    KINDS.get_or_init(|| {
        let reg = registry();
        let of = |s: u16| {
            let info = reg.info(s);
            if info.has(flag::SHAPE_BY_ENTITY | flag::SHAPE_BY_PLACE) || reg.block_of(s).name == "moving_piston" {
                return (false, false);
            }
            let shape = &reg.shapes[info.shape as usize];
            let dry = crate::data::behavior::fluid(s).0 == crate::data::behavior::EMPTY && crate::game::mob::fluid::of(s).is_empty();
            (shape.is_empty() && dry, shape.iter().all(|b| b[4] <= 1.0))
        };
        (0..reg.state_count() as u16).map(of).collect()
    })
    .get(state as usize)
    .copied()
    .unwrap_or_default()
}

impl Sim {
    /// What there is around a player as it is now.
    pub(super) fn nook(&self, p: &Player) -> Nook {
        Nook::of(&self.world, p)
    }
}

impl Nook {
    /// The same for a player of this world.
    pub fn of(world: &World, p: &Player) -> Nook {
        let (now, dim, pos) = (world.edits_begun(), world.dim, p.feet());
        // (Only one thread at a time has a player's turn: nobody waits here.)
        let mut kept = p.nook.lock();
        let mut nook = *kept;
        if nook.known == Some(now) && nook.suits(dim, pos) {
            return nook;
        }
        let same = |known: u64| nook.chunks().all(|c| world.last_edit(c).is_some_and(|e| e <= known));
        if nook.suits(dim, pos) && nook.known.is_some_and(same) {
            nook.known = Some(now);
            #[cfg(test)]
            {
                let seen = Nook::look_at(world, Nook { air: 0, open: 0, low: 0, ..nook });
                assert_eq!((nook.air, nook.open, nook.low), (seen.air, seen.open, seen.low), "a block changed and nobody noticed");
            }
        } else {
            let corner = |v: f64| v.round() as i32 - WIDE / 2;
            let at = [corner(pos[0]), pos[1].below().saturating_sub(*UP.end()), corner(pos[2])];
            nook = Nook::look_at(world, Nook { at, dim, known: Some(now), ..Default::default() });
        }
        *kept = nook;
        nook
    }

    /// The same box as it is now. (Nothing is known of it if some of it is not in memory.)
    fn look_at(world: &World, mut nook: Nook) -> Nook {
        let at = nook.at;
        if at.iter().any(|v| v.unsigned_abs() > 1 << 30) {
            return Nook::default();
        }
        for c in nook.chunks() {
            let read = world.with_loaded_chunk(c, |chunk| {
                for z in (at[2]..at[2] + WIDE).filter(|z| z >> 4 == c.z) {
                    for x in (at[0]..at[0] + WIDE).filter(|x| x >> 4 == c.x) {
                        // (Over the highest block there is air.)
                        let top = (chunk.top(HM_WORLD_SURFACE, x, z) - at[1]).clamp(0, HIGH);
                        let column = 1u128 << ((z - at[2]) * WIDE + x - at[0]);
                        let above = (top..HIGH).fold(0, |all, y| all | column << (y * WIDE * WIDE));
                        (nook.air, nook.open, nook.low) = (nook.air | above, nook.open | above, nook.low | above);
                        for y in 0..top {
                            let (state, bit) = (chunk.at(x, at[1] + y, z), column << (y * WIDE * WIDE));
                            if registry().info(state).has(flag::AIR) {
                                (nook.air, nook.open, nook.low) = (nook.air | bit, nook.open | bit, nook.low | bit);
                                continue;
                            }
                            let (open, low) = kind(state);
                            nook.open |= if open && !crate::game::mob::blocks::climbable(state) { bit } else { 0 };
                            nook.low |= if low { bit } else { 0 };
                        }
                    }
                }
            });
            if read.is_none() {
                return Nook::default();
            }
        }
        nook
    }
}

impl Nook {
    /// The chunks it reaches into.
    fn chunks(&self) -> impl Iterator<Item = ChunkPos> + use<> {
        let [x, _, z] = self.at;
        (x >> 4..=(x + WIDE - 1) >> 4).flat_map(move |cx| (z >> 4..=(z + WIDE - 1) >> 4).map(move |cz| ChunkPos { x: cx, z: cz }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::collide::Who;
    use crate::game::mob::view::{Region, has_collision_for};
    use crate::game::sim::environment_tests::join;
    use crate::game::sim::redstone_tests::{sim, st};

    /// What it says is what the blocks say, wherever the player goes and whatever is built around them.
    #[test]
    fn it_knows_what_is_there() {
        let mut s = sim("nook");
        let (id, _rx) = join(&mut s, [0.5, -50.0, 0.5]);
        let mut r = fastrand::Rng::with_seed(7);
        let blocks = [
            st("stone", &[]),
            st("water", &[("level", "0")]),
            st("ladder", &[]),
            st("oak_fence", &[]),
            st("short_grass", &[]),
            st("scaffolding", &[]),
            st("vine", &[("north", "true")]),
            st("powder_snow", &[]),
            st("fire", &[]),
            st("bamboo", &[]),
            st("oak_slab", &[("type", "bottom")]),
        ];
        let (mut said, mut asked) = ([0; 3], 0);
        for round in 0..400 {
            // (On both sides of the border of chunks, and of 0.)
            let at = [r.f64() * 6.0 - 3.0, -50.0 + r.f64() * 4.0, r.f64() * 6.0 - 3.0];
            let p = s.players.get_mut(&id).unwrap();
            (p.snap.pos.x, p.snap.pos.y, p.snap.pos.z) = (at[0], at[1], at[2]);
            let here = at.map(|v| v.floor() as i32);
            for _ in 0..r.usize(..3) {
                let to = [here[0] + r.i32(-2..3), here[1] + r.i32(-3..6), here[2] + r.i32(-2..3)];
                let state = if r.u8(..4) == 0 { blocks[r.usize(..blocks.len())] } else { ids::AIR };
                s.world.set_block(to[0], to[1], to[2], state);
            }
            let (p, region) = (&s.players[&id], Region::new(&s.world));
            let nook = s.nook(p);
            for _ in 0..30 {
                let lo = [here[0] + r.i32(-3..3), here[1] + r.i32(-3..6), here[2] + r.i32(-3..3)];
                let hi = lo.map(|v| v + r.i32(0..3));
                let all = |f: &dyn Fn(u16) -> bool| (lo[0]..=hi[0]).all(|x| (lo[1]..=hi[1]).all(|y| (lo[2]..=hi[2]).all(|z| f(s.world.get_block(x, y, z)))));
                let area = Aabb { min: lo.map(|v| v as f64 + r.f64() * 0.9), max: hi.map(|v| v as f64 + 0.95) };
                asked += 1;
                if nook.is_air(lo, hi) {
                    said[0] += 1;
                    assert!(all(&|b| b == ids::AIR), "{round}");
                }
                if nook.is_open(lo, hi) {
                    said[1] += 1;
                    let feels = |b: u16| crate::data::behavior::fluid(b).0 != crate::data::behavior::EMPTY || crate::game::mob::blocks::climbable(b);
                    assert!(all(&|b| !feels(b)), "{round}");
                }
                if nook.no_walls(&area) {
                    said[2] += 1;
                    assert!(!has_collision_for(&region, &Who::player(p), &area), "{round}");
                }
            }
        }
        // (And it does say so.)
        assert!(said.iter().all(|n| *n > asked / 20), "{said:?} of {asked}");
    }
}
