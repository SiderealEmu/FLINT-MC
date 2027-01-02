//! Where Java clients say they are, held to what the server finds
//! (`ServerGamePacketListenerImpl.handlePlayerPositionChange`): the server makes the same move
//! with its own copy of the player, walls, steps, cobwebs and all. Whoever went much too far,
//! came out somewhere else or is now inside something they were not in before is put back.
//!
//! Bedrock clients are only kept from passing the world border: Mojang's server for them
//! compares every tick's input with its own result, which is another matter.

use super::*;
use crate::game::collide::Who;
use crate::game::mob::motion;
use crate::game::mob::types_gen::attr;
use crate::game::mob::view::{Region, boxes_in_way, has_collision_but_for_blocks, has_collision_for};
use std::time::Instant;

/// How much two boxes may overlap and still only touch (`1.0E-5F`).
const TOUCH: f64 = 1.0e-5_f32 as f64;

/// How many moves a client has time for. A game that stood still (a frame that took long, a
/// connection that stalled, a slow tick here) makes up for it: up to ten moves at once from
/// Minecraft after a slow frame, which is 10.9 blocks for a player who sprints and flies.
/// Vanilla takes that for one jump and puts the player back (but never the owner of a single
/// player world). Here a move that the time was there for only has to be a possible one by
/// itself. Over time nobody gets further than vanilla lets them.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    moves: f32,
    /// When it was last added to.
    at: Option<Instant>,
}

impl Default for Budget {
    fn default() -> Self {
        Budget { moves: Budget::START, at: None }
    }
}

impl Budget {
    const START: f32 = 20.0;
    /// Five seconds' worth.
    const MOST: f32 = 100.0;
    /// Moves a second: the 20 a client makes, and a little for clocks that differ.
    const RATE: f32 = 21.0;

    /// A move came in at `now`; whether there was time for it.
    pub fn spend(&mut self, now: Instant) -> bool {
        if let Some(at) = self.at.replace(now) {
            self.moves = (self.moves + now.saturating_duration_since(at).as_secs_f32() * Self::RATE).min(Self::MOST);
        }
        let fine = self.moves >= 1.0;
        if fine {
            self.moves -= 1.0;
        }
        fine
    }
}

/// The moves a player's client made since the last tick.
#[derive(Clone, Copy, Debug, Default)]
pub struct Steps {
    /// The tick they came after.
    tick: u64,
    /// Where the player was then (`firstGoodX` and so on).
    from: [f64; 3],
    /// How many (`receivedMovePacketCount - knownMovePacketCount`).
    count: u32,
    /// How often the player had been put somewhere else.
    placed: u32,
    /// The time there was for them (those of a vehicle count too).
    pub budget: Budget,
}

/// What came of a client's move when the server made it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Went {
    /// Where it ended.
    pub to: [f64; 3],
    /// How far it was to go, for the blocks on the way.
    pub asked: [f64; 3],
    /// How far it got.
    pub moved: [f64; 3],
    /// The client is believed.
    pub fine: bool,
}

/// What a player runs into: blocks, the world border, boats and the like.
pub(super) struct Walls<'a> {
    region: Region<'a>,
    /// Mostly there are no blocks in the way at all.
    nook: super::nook::Nook,
    border: crate::world::border::Edges,
    pub who: Who<'static>,
    /// Among them are those nobody walks through,
    mobs: &'a super::moblist::MobList,
    /// but for what the player rides.
    mount: Option<i32>,
    /// There are such mobs in the level.
    solids: bool,
}

/// Whether a block fills all of its place for everybody.
pub(super) fn whole_block(state: u16) -> bool {
    let reg = registry();
    let info = reg.info(state);
    !info.has(flag::SHAPE_BY_ENTITY) && *reg.shapes[info.shape as usize] == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
}

/// The types of mobs that nobody walks through (`Mob::solid`: `canBeCollidedWith`), some of them only at times.
pub(super) fn solid_types() -> &'static [u16] {
    use crate::game::mob::types_gen::{TYPES, base, id};
    static THEM: std::sync::OnceLock<Vec<u16>> = std::sync::OnceLock::new();
    THEM.get_or_init(|| (0..TYPES.len() as u16).filter(|&t| t == id::SHULKER || t == id::HAPPY_GHAST || TYPES[t as usize].is_a(base::ABSTRACTBOAT)).collect())
}

/// Blocks in one move, along either side.
const FURTHEST_SNEAK: f64 = 32.0;

impl Walls<'_> {
    /// Whether there is something in `area` that nobody walks through, of whose box `f` says so.
    fn any_solid(&self, area: &Aabb, mut f: impl FnMut(Aabb) -> bool) -> bool {
        #[cfg(test)]
        assert!(self.solids || !self.mobs.any_near(area, |m| m.solid && m.alive()), "somebody is in the way");
        self.solids && self.mobs.any_near(area, |m| m.solid && m.alive() && Some(m.id) != self.mount && f(m.bb()))
    }

    /// All of it in `area`.
    pub fn boxes(&self, from: &Aabb, area: &Aabb, out: &mut Vec<Aabb>) {
        out.clear();
        out.extend(self.who.walls(self.border, area));
        if !self.nook.no_walls(area) || self.region.moves_in(area) {
            boxes_in_way(&self.region, &self.who, from, area, out);
        }
        self.any_solid(area, |b| {
            out.push(b);
            false
        });
    }

    /// `noCollision`.
    pub fn free(&self, area: &Aabb) -> bool {
        !(if self.nook.no_walls(area) { has_collision_but_for_blocks(&self.region, &self.who, area) } else { has_collision_for(&self.region, &self.who, area) })
            && !self.any_solid(area, |_| true)
            && !self.who.walls(self.border, area).any(|b| b.intersects(area))
    }

    /// `isEntityCollidingWithAnythingNew`: `now` touches something that `before` did not.
    fn enters(&self, before: &Aabb, now: &Aabb) -> bool {
        let who = Who { feet: before.min[1], ..self.who };
        let (before, now) = (shrunk(before, TOUCH), shrunk(now, TOUCH));
        self.any_solid(&now, |b| !b.intersects(&before)) || motion::enters_blocks(&self.region, &who, &before, &now)
    }

    /// `Player.maybeBackOffFromEdge`: how far of `d` a player goes, whose box is `bb`.
    pub fn kept_on_edge(&self, p: &Player, bb: &Aabb, d: [f64; 3]) -> [f64; 3] {
        if !p.env.sneaking || p.is_flying() || d[1] > 0.0 || d[0] == 0.0 && d[2] == 0.0 {
            return d;
        }
        // (Nobody sneaks this far in one move.)
        if d[0].abs().max(d[2].abs()) > FURTHEST_SNEAK {
            return d;
        }
        // `isAboveGround`.
        let step = p.attr(attr::STEP_HEIGHT);
        let left = step - p.fall_distance;
        let under = Aabb { min: [bb.min[0] + 1.0e-7, bb.min[1] - left - 1.0e-7, bb.min[2] + 1.0e-7], max: [bb.max[0] - 1.0e-7, bb.min[1], bb.max[2] - 1.0e-7] };
        if p.melee.grounded || left > 0.0 && !self.free(&under) { self.back_off(bb, d, step) } else { d }
    }

    /// For a sneaking player on the ground: no further over an edge than it
    /// could step down.
    fn back_off(&self, bb: &Aabb, d: [f64; 3], step: f64) -> [f64; 3] {
        let falls = |x: f64, z: f64| {
            let e = 1.0e-7;
            self.free(&Aabb { min: [bb.min[0] + e + x, bb.min[1] - step - e, bb.min[2] + e + z], max: [bb.max[0] - e + x, bb.min[1], bb.max[2] - e + z] })
        };
        let less = |v: f64| if v.abs() <= 0.05 { 0.0 } else { v - v.signum() * 0.05 };
        let (mut x, mut z) = (d[0], d[2]);
        while x != 0.0 && falls(x, 0.0) {
            x = less(x);
        }
        while z != 0.0 && falls(0.0, z) {
            z = less(z);
        }
        while x != 0.0 && z != 0.0 && falls(x, z) {
            (x, z) = (less(x), less(z));
        }
        [x, d[1], z]
    }
}

fn shrunk(b: &Aabb, by: f64) -> Aabb {
    Aabb { min: b.min.map(|v| v + by), max: b.max.map(|v| v - by) }
}

impl Sim {
    /// What player `p` runs into.
    pub(super) fn walls_for(&self, p: &Player) -> Walls<'_> {
        Walls { region: Region::new(&self.world), nook: self.nook(p), border: self.border_for(p.snap.id), who: Who::player(p), mobs: &self.mobs.list, mount: p.vehicle, solids: self.mobs.list.sections.may_have(solid_types()) }
    }

    /// `moved too quickly`: further since the last tick than 10 blocks for each move (17 with
    /// an elytra) on top of the speed the server knows of. Several moves at once from a client
    /// that makes up for lost time are looked at one by one (`Budget`).
    pub(super) fn moves_too_fast(&mut self, id: i32, pos: Pos) -> bool {
        let runs = self.tick_runs_normally();
        let (tick, check, glides) = (self.tick, self.rules.bool("player_movement_check"), self.rules.bool("elytra_movement_check"));
        let Some(p) = self.players.get_mut(&id) else { return false };
        let (at, placed) = (p.feet(), p.placed.load(std::sync::atomic::Ordering::Relaxed));
        let s = &mut p.env.steps;
        if s.tick != tick || s.count == 0 || s.placed != placed {
            *s = Steps { tick, from: at, count: 0, placed, budget: s.budget };
        }
        s.count += 1;
        let in_time = s.budget.spend(crate::journal::instant());
        if !runs || !check || (p.fall_flying && !glides) {
            return false;
        }
        let count = if s.count > 5 { 1 } else { s.count };
        let too_far = |from: [f64; 3], moves: u32| {
            let far = motion::len2([pos.x - from[0], pos.y - from[1], pos.z - from[2]]);
            far - motion::len2(p.melee.server_vel) > if p.fall_flying { 300.0 } else { 100.0 } * moves as f64
        };
        too_far(s.from, count) && (!in_time || too_far(at, 1))
    }

    /// `Entity.move` for what the client says it did, and whether that can be.
    pub(super) fn client_went(&self, id: i32, pos: Pos) -> Option<Went> {
        let p = self.players.get(&id)?;
        let from = p.feet();
        let mut d = [pos.x - from[0], pos.y - from[1], pos.z - from[2]];
        let by = p.env.held;
        if by != [0.0; 3] {
            d = [d[0] * by[0], d[1] * by[1], d[2] * by[2]];
        }
        if p.gamemode == 3 {
            return Some(Went { to: [pos.x, pos.y, pos.z], asked: d, moved: d, fine: true });
        }
        let (bb, step) = (p.bb(), p.attr(attr::STEP_HEIGHT));
        let mut walls = self.walls_for(p);
        d = walls.kept_on_edge(p, &bb, d);
        let moved = motion::collide_stepping(&bb, d, step as f32, p.melee.grounded, |area, out| walls.boxes(&bb, area, out));
        let gone = motion::len2(moved);
        let to = if gone > 1.0e-7 || motion::len2(d) - gone < 1.0e-7 { [from[0] + moved[0], from[1] + moved[1], from[2] + moved[2]] } else { from };
        // Up and down are never held against the client.
        let off = (pos.x - to[0]).powi(2) + (pos.z - to[2]).powi(2);
        let wrong = off > 0.0625 && p.gamemode != 1 && p.impulse_grace == 0;
        walls.who.feet = to[1];
        let now = Aabb::at([pos.x, pos.y, pos.z], p.width(), p.height());
        let fine = (!wrong || !walls.free(&bb)) && !walls.enters(&bb, &now);
        if wrong {
            log::warn!("{} moved wrongly!", p.snap.name);
        }
        Some(Went { to, asked: d, moved, fine })
    }

    /// A client says that it is where it was: the ground under it counts, as do the hold of a
    /// cobweb it frees itself from and the slowness of soul sand.
    pub(super) fn stays(&mut self, id: i32, pos: Pos) {
        self.moves_too_fast(id, pos);
        let at = [pos.x, pos.y, pos.z];
        if let Some(p) = self.players.get(&id) {
            self.note_floating(id, 0.0, p.melee.stopped_below);
        }
        self.stepped_on(id, pos);
        self.player_moved_along(id, pos, pos, Some(Went { to: at, asked: [0.0; 3], moved: [0.0; 3], fine: true }));
        // A step that was due already is taken by a move to nowhere too.
        if let Some(p) = self.players.get(&id).filter(|p| p.emit.move_dist > p.emit.next_step) {
            self.walked(id, [0.0; 3], at, p.melee.grounded);
        }
        if let Some(p) = self.players.get_mut(&id) {
            p.stands(pos.on_ground, at, [0.0; 3]);
            (p.melee.known, p.melee.known_tick) = ([0.0; 3], self.tick);
        }
        self.player_falls(id, pos, pos);
    }

    /// Whether what stands under player `p` holds it up right where it is.
    pub(super) fn held_up(&self, id: i32) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        if self.on_structure(id) {
            return true;
        }
        let at = p.feet();
        // Mostly a whole block under the middle of the feet.
        if at[1] == at[1].floor() && whole_block(self.bs([at[0].floor() as i32, at[1] as i32 - 1, at[2].floor() as i32])) {
            return true;
        }
        let (walls, bb, down) = (self.walls_for(p), p.bb(), [0.0, -0.01, 0.0]);
        let mut boxes = Vec::new();
        walls.boxes(&bb, &motion::expand_towards(&bb, down), &mut boxes);
        motion::collide_with(down, &bb, &boxes)[1] == 0.0
    }

    /// `ServerPlayerGameMode.isInRangeOfGround`: less than a block above something, and in
    /// nothing.
    pub(super) fn just_above_ground(&self, id: i32) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        let (walls, bb) = (self.walls_for(p), p.bb());
        if !walls.free(&bb) {
            return false;
        }
        let mut boxes = Vec::new();
        walls.boxes(&bb, &motion::expand_towards(&bb, [0.0, -1.0, 0.0]), &mut boxes);
        motion::collide_with([0.0, -1.0, 0.0], &bb, &boxes)[1] > -1.0
    }

    /// A client is not believed: back to where it was, looking as it says it does.
    pub(super) fn put_back(&mut self, id: i32, look: Pos) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let back = Pos { yaw: look.yaw, pitch: look.pitch, ..p.snap.pos };
        p.snap.pos = back;
        p.melee.server_vel = [0.0; 3];
        p.env.held = [0.0; 3];
        p.send(Event::Teleport(back));
        p.moved = true;
        self.any_moved = true;
    }
}
