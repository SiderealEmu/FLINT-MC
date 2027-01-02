//! What is around most dropped items, orbs, falling blocks and lit TNT on the move is air, water
//! and blocks that do nothing to who goes through them. What vanilla finds out block by block and
//! step by step (`mob/way.rs`) is told at a glance there, and the currents of a block of water are
//! worked out once in a tick for all that swim in it.

use super::bed::Live;
use super::item_motion::{camera_height, len2};
use super::projectile::blocks::leaves_shots_alone;
use super::update::P;
use super::*;
use crate::game::mob::blocks::{self as mblocks, Special};
use crate::game::mob::fluid::{self as mfluid, Fluid};
use crate::game::mob::motion;
use crate::game::mob::view::BlockView;
use crate::game::mob::way::{self, Move};
use crate::game::physics::Whole;
use std::sync::OnceLock;

/// What a block does to those who go through it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Does {
    Nothing,
    /// There is water in it, and that is all.
    Wets,
    Something,
}

fn does(state: u16) -> Does {
    static T: OnceLock<Vec<Does>> = OnceLock::new();
    let look = |s: u16| {
        let (reg, f) = (registry(), mfluid::of(s));
        // (Only falling blocks crush frogspawn.)
        let plain = mblocks::special(s) == Special::None && !mblocks::breaks_fall(s) && reg.block_of(s).name != "frogspawn";
        if plain && leaves_shots_alone(s) {
            Does::Nothing
        } else if plain && f.is_water() && !Sim::reacts_to_entities(s) && !flora::is_big_dripleaf(s) {
            Does::Wets
        } else {
            Does::Something
        }
    };
    T.get_or_init(|| (0..registry().state_count()).map(|s| look(s as u16)).collect())[state as usize]
}

/// The blocks around a longer way are not looked through (as in `way::walk`).
const MOST: i64 = 24;
/// What is nearer to the surface than this is looked at closely.
const HAIR: f64 = 1.0e-5;

/// Whether something `size` wide and high touches water on its way, if that is all that may come of
/// it. `None`: that takes a closer look (`way::walk`).
pub(super) fn plain_way(v: &Live, moves: &[Move], size: f64) -> Option<bool> {
    let mut wet = false;
    for m in moves {
        let (lo, hi) = way::around(m, [size, size]);
        if (0..3).map(|i| (hi[i] - lo[i] + 1) as i64).product::<i64>() > MOST {
            return None;
        }
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                for x in lo[0]..=hi[0] {
                    match does(v.block(x, y, z)) {
                        Does::Nothing => {}
                        Does::Wets => wet = true,
                        Does::Something => return None,
                    }
                }
            }
        }
    }
    if !wet {
        return Some(false);
    }
    // Where a short way ends, all of the box counts. So it is in the water for sure if the middle of its
    // bottom is.
    let [m] = moves else { return None };
    let d: [f64; 3] = std::array::from_fn(|a| m.to[a] - m.from[a]);
    let p = [m.to[0].below(), (m.to[1] + HAIR).below(), m.to[2].below()];
    let f = mfluid::of(v.block(p[0], p[1], p[2]));
    let under = |height: f32| m.to[1] + 2.0 * HAIR < p[1] as f64 + height as f64;
    (len2(d) < 0.99 && f.is_water() && (under(f.own_height()) || under(motion::fluid_height(v, f, p[0], p[1], p[2])))).then_some(true)
}

/// The water or lava of a block: how high it stands, up to where eyes are in it, and where it flows.
#[derive(Clone, Copy)]
pub(super) struct Current {
    pub(super) height: f32,
    pub(super) camera: f32,
    pub(super) flow: [f64; 3],
}

impl Current {
    fn of(v: &Live, f: Fluid, [x, y, z]: P) -> Current {
        Current { height: motion::fluid_height(v, f, x, y, z), camera: camera_height(v, f, x, y, z), flow: motion::flow(v, f, x, y, z) }
    }
}

/// The currents worked out so far, as long as no block changes: whoever swims in the same block of
/// water, or lies there with others at the end of a channel, is pushed alike.
#[derive(Default)]
pub(super) struct Currents {
    /// How many blocks had changed (`World::block_changes`).
    changes: u64,
    kept: Vec<Option<(P, Current)>>,
}

/// How many are kept: 8 by 8, those further on take the place of others. (Items come one after the
/// other as they were dropped, so most are close to the one before.)
const KEPT: usize = 64;

impl Currents {
    pub(super) fn at(&mut self, v: &Live, f: Fluid, p: P) -> Current {
        let now = v.0.block_changes();
        if self.changes != now || self.kept.is_empty() {
            self.changes = now;
            self.kept.clear();
            self.kept.resize(KEPT, None);
        }
        let place = &mut self.kept[((p[0] & 7) | (p[2].wrapping_add(p[1] * 3) & 7) << 3) as usize];
        if let Some((at, c)) = place
            && *at == p
        {
            #[cfg(test)]
            {
                let new = Current::of(v, f, p);
                assert_eq!((c.height, c.camera, c.flow), (new.height, new.camera, new.flow), "the current kept for {p:?}");
            }
            return *c;
        }
        let c = Current::of(v, f, p);
        *place = Some((p, c));
        c
    }
}
