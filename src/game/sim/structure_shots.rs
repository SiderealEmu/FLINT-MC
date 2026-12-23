//! Shots and what players throw against moving structures (plugin API 0.84).
//!
//! A solid structure stops what flies as blocks of the world do: snowballs burst, fireballs go
//! off, pearls take their thrower there, and arrows and tridents stick in it and go along. Its
//! blocks do nothing by themselves (no bell rings, no TNT is lit); plugins hear of the hit, and
//! may let the shot fly on through.
//!
//! Shots have their turns before the structures move on. So a shot is held against where the
//! structure is now at the start of its way and where it will be at the end of it, which is what
//! players see, and nothing slips through one that goes fast.

use super::plugins::{api_direction, state_string};
use super::projectile::{Aboard, BlockHit, clip_flight, shot_who};
use super::*;
use crate::game::mob::decor::moving;
use crate::game::mob::projectile::{self as pj, Class, Stuck};
use crate::game::mob::types_gen::id as ty;
use crate::game::mob::{Mob, angle_of, motion};
use crate::game::turn;
use crate::plugin as pl;

type P3 = [f64; 3];

/// How far from a block an arrow in it may be: it is drawn back a little along each axis.
const NEAR: f64 = 0.1;

fn minus(a: P3, b: P3) -> P3 {
    [0, 1, 2].map(|i| a[i] - b[i])
}
fn long(a: P3) -> f64 {
    a.iter().map(|v| v * v).sum::<f64>().sqrt()
}

/// The side of the world (as faces are numbered) nearest to where a side of a structure looks.
fn side_in_world(face: u8, q: turn::Quat) -> u8 {
    let (x, y, z) = place::DIRS[face as usize];
    let d = turn::turned(q, [x as f64, y as f64, z as f64]);
    let i = (0..3).max_by(|&a, &b| d[a].abs().total_cmp(&d[b].abs())).unwrap_or(1);
    [4, 0, 2][i] + (d[i] > 0.0) as u8
}

/// Whether something at that point of a structure touches a block of it.
fn holds(part: &moving::Part, pos: P3) -> bool {
    let p: P3 = [0, 1, 2].map(|i| pos[i] - part.at[i] as f64 + 0.5);
    moving::bodies(part).any(|b| (0..3).all(|i| p[i] >= b[i] - NEAR && p[i] <= b[i + 3] + NEAR))
}

/// Which way an arrow points in a structure that is turned like this. (Its angles are not those
/// of a look: they grow the other way.)
fn points(m: &Mob, q: turn::Quat) -> P3 {
    turn::turned(turn::undone(q), motion::view_vector(-m.pitch, -m.yaw))
}

impl Sim {
    /// The first thing that stops a shot on its way in this tick: a block, the world border or
    /// a block of a solid structure.
    pub(super) fn clip_way(&self, m: &Mob, from: P3, to: P3) -> Option<BlockHit> {
        let hit = clip_flight(&self.world, &shot_who(m), from, to);
        if self.mobs.moving.is_empty() || from == to {
            return hit;
        }
        let way = long(minus(to, from));
        let mut best = hit.map_or(1.0, |h| long(minus(h.pos, from)) / way);
        let mut first = hit;
        for &id in self.mobs.moving.keys() {
            let Some(s) = self.mobs.list.get(&id).filter(|s| !s.removed) else { continue };
            let Some(on) = moving::of(s).filter(|s| s.solid().is_some()) else { continue };
            // (A structure goes no further than that in a tick, but for one that is sent
            // somewhere at once.)
            if long(minus(s.pos, from)) > on.radius() + way + 16.0 || pj::proj(m).is_some_and(|p| p.pierced.as_ref().is_some_and(|l| l.contains(&id))) {
                continue;
            }
            let Some((met, at)) = on.stops(s.pos, from, to).filter(|(met, _)| met.t < best) else { continue };
            best = met.t;
            let pos = on.soon(s.pos, at);
            let face = side_in_world(met.face, on.soon_turned());
            let (x, y, z) = place::DIRS[face as usize];
            // The place in front of that face is the one the shot is in.
            let front = [pos[0] + x as f64 * 0.01, pos[1] + y as f64 * 0.01, pos[2] + z as f64 * 0.01].map(|v| v.floor() as i32);
            let aboard = Aboard { structure: id, at: met.at, face: met.face, far: way * met.t };
            first = Some(BlockHit { pos, block: [front[0] - x, front[1] - y, front[2] - z], face, inside: false, border: false, aboard: Some(aboard) });
        }
        first
    }

    /// A shot is at a block of a structure, and plugins hear of it: the block, unless one of
    /// them lets it fly on (then it goes through all of that structure).
    pub(super) fn structure_stops(&mut self, m: &mut Mob, shooter: Option<i32>, on: &Aboard, at: P3) -> Option<u16> {
        let state = self.part_state(on.structure, on.at)?;
        if !self.plugins.wants(pl::Ev::StructureShot) {
            return Some(state);
        }
        let [x, y, z] = on.at;
        let hit = pl::StructureHit {
            pos: pl::StructurePos { structure: on.structure, x, y, z },
            block: state_string(state),
            face: api_direction(on.face),
            at: pl::Vec3 { x: at[0], y: at[1], z: at[2] },
            distance: on.far,
        };
        let projectile = self.api_mob(m);
        self.plugins.hitting = m.custom_data.as_deref().map(|d| (m.id, d.clone()));
        let stops = self.with_plugins(|rt, h| rt.on_structure_shot(h, &projectile, shooter, &hit)).unwrap_or(true);
        self.plugins.hitting = None;
        if !stops {
            pj::proj_mut(m)?.pierced.get_or_insert_default().push(on.structure);
            return None;
        }
        // (Plugins may have taken the block away.)
        self.part_state(on.structure, on.at)
    }

    fn part_state(&self, structure: i32, at: [i32; 3]) -> Option<u16> {
        let m = self.mobs.list.get(&structure).filter(|m| !m.removed)?;
        Some(moving::of(m)?.part(at)?.state)
    }

    /// An arrow or a trident has just hit a block of a structure: it goes where that goes.
    pub(super) fn stick_to(&self, m: &mut Mob, on: &Aboard) {
        let Some(s) = self.mobs.list.get(&on.structure) else { return };
        let Some(ship) = moving::of(s) else { return };
        let q = ship.soon_turned();
        let pos = turn::turned(turn::undone(q), minus(m.pos, ship.soon(s.pos, [0.0; 3])));
        let stuck = Stuck { structure: on.structure, at: on.at, pos, points: points(m, q), was: m.pos };
        if let Some(p) = pj::proj_mut(m) {
            p.stuck = Some(stuck);
        }
    }

    /// An arrow that sticks in nothing any more, or came with its chunk (which structure it was
    /// in is not saved): it sticks in the block of a structure that is there, if one is.
    pub(super) fn stick_again(&self, m: &mut Mob) -> bool {
        let found = self.mobs.moving.keys().find_map(|&structure| {
            let s = self.mobs.list.get(&structure).filter(|s| !s.removed)?;
            let ship = moving::of(s).filter(|ship| ship.solid().is_some())?;
            if long(minus(s.pos, m.pos)) > ship.radius() + 1.0 {
                return None;
            }
            let pos = ship.inside(s.pos, m.pos);
            // The places it is in or next to.
            let [low, high] = [-NEAR, NEAR].map(|d| pos.map(|v| (v + d).round() as i32));
            let near = (0..8).map(|i| [0, 1, 2].map(|k| if i >> k & 1 == 0 { low[k] } else { high[k] }));
            let at = near.into_iter().find(|&at| ship.part(at).is_some_and(|p| holds(p, pos)))?;
            Some(Stuck { structure, at, pos, points: points(m, ship.turn), was: m.pos })
        });
        if let (Some(on), Some(p)) = (found, pj::proj_mut(m)) {
            p.stuck = Some(on);
        }
        found.is_some()
    }

    /// Whether the block an arrow sticks in is still there.
    pub(super) fn holds_shot(&self, on: &Stuck) -> bool {
        let Some(m) = self.mobs.list.get(&on.structure).filter(|m| !m.removed) else { return false };
        moving::of(m).filter(|s| s.solid().is_some()).and_then(|s| s.part(on.at)).is_some_and(|p| holds(p, on.pos))
    }

    /// The structures have moved: what sticks in them is where they are.
    pub(super) fn carry_shots(&mut self) {
        let mut go = Vec::new();
        for kind in [ty::ARROW, ty::SPECTRAL_ARROW, ty::TRIDENT] {
            for m in self.mobs.list.of_kind(kind) {
                let Some(on) = pj::proj(m).filter(|p| p.in_ground && !p.no_physics).and_then(|p| p.stuck) else { continue };
                let Some(s) = self.mobs.list.get(&on.structure).filter(|s| !s.removed) else { continue };
                let Some(ship) = moving::of(s) else { continue };
                let pos = ship.out(s.pos, on.pos);
                let d = turn::turned(ship.turn, on.points);
                let (yaw, pitch) = (angle_of(d[0], d[2]), angle_of(d[1], (d[0] * d[0] + d[2] * d[2]).sqrt()));
                let turned = mob::wrap_degrees(yaw - m.yaw).abs().max((pitch - m.pitch).abs()) > 0.1;
                if m.pos != on.was {
                    go.push((m.id, None));
                } else if long(minus(pos, m.pos)) > 1.0e-6 || turned {
                    go.push((m.id, Some((pos, if turned { (yaw, pitch) } else { (m.yaw, m.pitch) }))));
                }
            }
        }
        for (id, to) in go {
            let Some(m) = self.mobs.list.get_mut(&id) else { continue };
            let Some((pos, (yaw, pitch))) = to else {
                pj::proj_mut(m).unwrap().stuck = None;
                continue;
            };
            pj::proj_mut(m).unwrap().stuck.as_mut().unwrap().was = pos;
            (m.pos, m.yaw, m.head_yaw, m.pitch) = (pos, yaw, yaw, pitch);
            m.mark_moved();
        }
    }

    /// Whether an entity is a shot in the air or stuck somewhere, which structures do not push
    /// (`clip_way` stops it; a bobber floats and lies as other things do).
    pub(super) fn flies(&self, id: i32) -> bool {
        self.mobs.list.get(&id).is_some_and(|m| pj::class(m.ty).is_some_and(|c| c != Class::Bobber))
    }
}
