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
use crate::game::mob::view::{self, Region, block_boxes_for, has_collision_for};

/// How much two boxes may overlap and still only touch (`1.0E-5F`).
const TOUCH: f64 = 1.0e-5_f32 as f64;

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
    border: crate::world::border::Edges,
    pub who: Who<'static>,
    /// The entities nobody walks through.
    solids: Vec<Aabb>,
}

impl Walls<'_> {
    /// All of it in `area`.
    pub fn boxes(&self, area: &Aabb, out: &mut Vec<Aabb>) {
        out.clear();
        out.extend(self.who.walls(self.border, area));
        block_boxes_for(&self.region, &self.who, area, out);
        out.extend(self.solids.iter().filter(|b| b.intersects(area)));
    }

    /// `noCollision`.
    fn free(&self, area: &Aabb) -> bool {
        !has_collision_for(&self.region, &self.who, area) && !self.solids.iter().any(|b| b.intersects(area))
    }

    /// `isEntityCollidingWithAnythingNew`: `now` touches something that `before` did not.
    fn enters(&self, before: &Aabb, now: &Aabb) -> bool {
        let (before, now) = (shrunk(before, TOUCH), shrunk(now, TOUCH));
        let new = |shape: &[Aabb]| shape.iter().any(|b| b.intersects(&now)) && !shape.iter().any(|b| b.intersects(&before));
        if self.solids.iter().any(|b| new(std::slice::from_ref(b))) {
            return true;
        }
        let who = Who { feet: before.min[1] - TOUCH, placing: true, ..self.who };
        let mut found = false;
        view::shapes_for(&self.region, &who, &now, &mut |shape| found |= new(shape));
        found
    }

    /// `Player.maybeBackOffFromEdge` for a sneaking player: no further over an edge than it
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
    /// The mobs and vehicles nobody walks through, by id: looked for again when a tick has
    /// passed or something new has come.
    pub(super) fn find_solids(&mut self) {
        let now = (self.tick, self.next_id);
        if self.mobs.solids.0 != now {
            let ids = &mut self.mobs.solids.1;
            ids.clear();
            ids.extend(self.mobs.list.values().filter(|m| m.solid).map(|m| m.id));
            self.mobs.solids.0 = now;
        }
    }

    /// What player `p` runs into. Call `find_solids` first.
    pub(super) fn walls_for(&self, p: &Player) -> Walls<'_> {
        let solids = self.mobs.solids.1.iter().filter_map(|id| self.mobs.list.get(id)).filter(|m| m.solid && m.alive() && Some(m.id) != p.vehicle);
        Walls { region: Region::new(&self.world), border: self.world.border(), who: Who::player(p), solids: solids.map(|m| m.bb()).collect() }
    }

    /// `moved too quickly`: further since the last tick than 10 blocks for each move (17 with
    /// an elytra) on top of the speed the server knows of.
    pub(super) fn moves_too_fast(&mut self, id: i32, pos: Pos) -> bool {
        let runs = self.tick_runs_normally();
        let (tick, check, glides) = (self.tick, self.rules.bool("player_movement_check"), self.rules.bool("elytra_movement_check"));
        let Some(p) = self.players.get_mut(&id) else { return false };
        let (at, placed) = (p.feet(), p.placed.load(std::sync::atomic::Ordering::Relaxed));
        let s = &mut p.env.steps;
        if s.tick != tick || s.count == 0 || s.placed != placed {
            *s = Steps { tick, from: at, count: 0, placed };
        }
        s.count += 1;
        if !runs || !check || (p.fall_flying && !glides) {
            return false;
        }
        let count = if s.count > 5 { 1 } else { s.count };
        let far = motion::len2([pos.x - s.from[0], pos.y - s.from[1], pos.z - s.from[2]]);
        far - motion::len2(p.melee.server_vel) > if p.fall_flying { 300.0 } else { 100.0 } * count as f64
    }

    /// `Entity.move` for what the client says it did, and whether that can be.
    pub(super) fn client_went(&mut self, id: i32, pos: Pos) -> Option<Went> {
        self.find_solids();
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
        if p.env.sneaking && !p.is_flying() && d[1] <= 0.0 && (d[0] != 0.0 || d[2] != 0.0) {
            // `isAboveGround`.
            let left = step - p.fall_distance;
            let under =
                Aabb { min: [bb.min[0] + 1.0e-7, bb.min[1] - left - 1.0e-7, bb.min[2] + 1.0e-7], max: [bb.max[0] - 1.0e-7, bb.min[1], bb.max[2] - 1.0e-7] };
            if p.melee.grounded || left > 0.0 && !walls.free(&under) {
                d = walls.back_off(&bb, d, step);
            }
        }
        let moved = motion::collide_stepping(&bb, d, step as f32, p.melee.grounded, |area, out| walls.boxes(area, out));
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
        self.player_moved_along(id, pos, pos, Some(Went { to: at, asked: [0.0; 3], moved: [0.0; 3], fine: true }));
        if let Some(p) = self.players.get_mut(&id) {
            p.melee.grounded = pos.on_ground;
            (p.melee.known, p.melee.known_tick) = ([0.0; 3], self.tick);
        }
        self.player_falls(id, pos, pos);
    }

    /// Whether what stands under player `p` holds it up right where it is.
    pub(super) fn held_up(&mut self, id: i32) -> bool {
        self.find_solids();
        let Some(p) = self.players.get(&id) else { return false };
        let (at, reg) = (p.feet(), registry());
        // Mostly a whole block under the middle of the feet.
        if at[1] == at[1].floor() {
            let info = reg.info(self.bs([at[0].floor() as i32, at[1] as i32 - 1, at[2].floor() as i32]));
            if !info.has(flag::SHAPE_BY_ENTITY) && *reg.shapes[info.shape as usize] == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]] {
                return true;
            }
        }
        let (walls, bb, down) = (self.walls_for(p), p.bb(), [0.0, -0.01, 0.0]);
        let mut boxes = Vec::new();
        walls.boxes(&motion::expand_towards(&bb, down), &mut boxes);
        motion::collide_with(down, &bb, &boxes)[1] == 0.0
    }

    /// `ServerPlayerGameMode.isInRangeOfGround`: less than a block above something, and in
    /// nothing.
    pub(super) fn just_above_ground(&mut self, id: i32) -> bool {
        self.find_solids();
        let Some(p) = self.players.get(&id) else { return false };
        let (walls, bb) = (self.walls_for(p), p.bb());
        if !walls.free(&bb) {
            return false;
        }
        let mut boxes = Vec::new();
        walls.boxes(&motion::expand_towards(&bb, [0.0, -1.0, 0.0]), &mut boxes);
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
