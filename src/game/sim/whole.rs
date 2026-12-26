//! Plugin blocks that take several places (`data::places`), put down, kept together and taken
//! away as one, and the seats players and mobs sit on (plugin API 0.105).
//!
//! Someone who sits rides an entity nobody sees, which stands at the seat and is there only as
//! long as they sit. It is not saved: who leaves the game or goes out of play while they sit is
//! kept as standing beside the block.

use super::plugins::{api_pos, game_dim};
use super::update::{P, fl};
use super::*;
use crate::data::blocks::flag;
use crate::data::places::{self, Whole};
use crate::game::mob::ride;
use crate::game::mob::view::Region;
use crate::game::physics::Aabb;
use crate::plugin as pl;

/// What somebody sits on: a seat of the block whose first place is `first`, or anywhere on it.
#[derive(Clone, Copy)]
pub struct Seat {
    first: P,
    of: On,
    /// They got up.
    left: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum On {
    /// One of its own seats.
    Own(usize),
    /// Where a plugin had them sit down (`sit-at`): which block that was, if there was one, and which
    /// way they looked.
    Any(Option<u16>, f32),
}

/// So many of a block's places show how it breaks, next to its first one.
const SEEN_BREAKING: usize = 3;

impl Sim {
    /// The first place of the block at `p`, which is where all that belongs to it is: `p` itself
    /// for a block of one place, or for a piece whose block is not there.
    pub(super) fn first_place(&self, p: P) -> P {
        let state = self.bs(p);
        let Some(w) = places::of(state).filter(|w| w.part != 0) else { return p };
        let first = w.first(p);
        if w.goes_with(self.bs(first)) == Some(0) { first } else { p }
    }

    /// The places of the block at `p` that are there, its first one first.
    pub(super) fn all_places(&self, p: P) -> Vec<P> {
        let first = self.first_place(p);
        match places::of(self.bs(first)).filter(|w| w.part == 0) {
            Some(w) => self.pieces(w, first).into_iter().map(|(at, _)| at).collect(),
            None => vec![p],
        }
    }

    /// What is there of a block whose first place is (or was) at `first`: where, and its state.
    fn pieces(&self, w: Whole, first: P) -> Vec<(P, u16)> {
        let here = w.all(first).enumerate().map(|(part, (at, _))| (part, at, self.bs(at)));
        here.filter(|&(part, _, state)| w.goes_with(state) == Some(part)).map(|(_, at, state)| (at, state)).collect()
    }

    /// Where a block goes when it is put at `first` without anybody asking for room, and the
    /// states of its places: each keeps the water that is there. None for a block of one place, or
    /// a state that is not its first one's.
    pub(super) fn whole_changes(&self, first: P, state: u16) -> Option<Vec<(P, u16)>> {
        let w = places::of(state).filter(|w| w.part == 0)?;
        let wet = |at: P, s: u16| {
            let water = crate::game::fluid::of(self.bs(at));
            kind::set_str(s, "waterlogged", if water.source && water.kind == crate::data::behavior::WATER { "true" } else { "false" })
        };
        Some(w.all(first).map(|(at, s)| (at, if at == first { state } else { wet(at, s) })).collect())
    }

    /// Put a block down in all its places, the first of `all` being its own. False when a plugin
    /// kept one of them from changing: then nothing of it stays.
    pub(super) fn put_whole(&mut self, all: &[(P, u16)], flags: u32) -> bool {
        let Some(&(first, state)) = all.first() else { return false };
        // (Another block that takes several places goes with the one of them that is needed here.)
        for &(at, state) in all {
            let there = self.bs(at);
            if let Some(old) = places::of(there).filter(|old| old.goes_with(state) != Some(old.part)) {
                self.clear_whole(old, old.first(at));
            }
        }
        // The others come first, unseen by their neighbours, so that none of it is ever there without
        // the rest.
        let mut before = Vec::new();
        let mut put = true;
        for &(at, state) in &all[1..] {
            let old = self.bs(at);
            if old != state {
                before.push((at, old));
                self.set_block_flags(at, state, fl::CLIENTS | fl::KNOWN_SHAPE | flags & fl::IMMEDIATE);
                put &= self.bs(at) == state;
            }
            if !put {
                break;
            }
        }
        let was = self.bs(first);
        if put && was != state {
            self.set_block_flags(first, state, flags);
        }
        if !put || kind::block(self.bs(first)) != kind::block(state) {
            for (at, old) in before.into_iter().rev() {
                self.set_block_flags(at, old, fl::CLIENTS | fl::KNOWN_SHAPE);
            }
            return false;
        }
        for (at, old) in before {
            let state = self.bs(at);
            if flags & fl::NEIGHBORS != 0 {
                self.update_neighbors_at(at, kind::block(old));
            }
            if flags & fl::KNOWN_SHAPE == 0 && places::of(state).is_some() {
                self.update_indirect_neighbour_shapes(old, at, fl::CLIENTS, update::UPDATE_LIMIT - 1);
                self.update_neighbour_shapes(state, at, fl::CLIENTS, update::UPDATE_LIMIT - 1);
            }
        }
        true
    }

    /// Take a block away from all its places, without a drop or a sound.
    pub(super) fn clear_whole(&mut self, w: Whole, first: P) {
        for (at, state) in self.pieces(w, first) {
            self.set_block_flags(at, crate::game::fluid::legacy_block(state), fl::ALL | fl::SUPPRESS_DROPS);
        }
    }

    /// A place of a block that takes several changed from `prev` to `state`: the others follow. If
    /// it is the same block still, they get the same values, and if it is gone, so are they.
    pub(super) fn whole_changed(&mut self, p: P, prev: u16, state: u16, flags: u32, limit: i32) {
        let Some(was) = places::of(prev) else { return };
        let first = was.first(p);
        if let Some(now) = places::of(state).filter(|_| was.goes_with(state) == Some(was.part)) {
            for (part, (at, s)) in now.all(first).enumerate() {
                let there = self.bs(at);
                if at == p || was.goes_with(there) != Some(part) {
                    continue;
                }
                let s = kind::set_str(s, "waterlogged", if kind::get_bool(there, "waterlogged") { "true" } else { "false" });
                if s != there {
                    self.set_block_flags(at, s, flags | fl::KNOWN_SHAPE);
                }
            }
            return;
        }
        let drop = flags & fl::SUPPRESS_DROPS == 0;
        let pieces = self.pieces(was, first);
        if was.part != 0 && pieces.first().is_some_and(|&(at, _)| at == first) {
            // (That takes the others along.)
            self.destroy_block_by(first, drop, limit, None);
            return;
        }
        let shown = registry().with_prop(prev, places::PART, "0");
        for (i, (at, state)) in pieces.into_iter().filter(|&(at, _)| at != p).enumerate() {
            // (One of these may have gone with another.)
            if self.bs(at) != state {
                continue;
            }
            if drop && i < SEEN_BREAKING {
                self.broadcast(Event::BlockBroken { by: 0, x: at[0], y: at[1], z: at[2], state: shown });
            }
            self.set_block_limit(at, crate::game::fluid::legacy_block(state), fl::ALL | flags & fl::SUPPRESS_DROPS, limit);
        }
    }

    // ---------- seats ----------

    /// Who sits on each seat of the block whose first place is `first`.
    fn on_seats(&self, first: P) -> Vec<Option<i32>> {
        let mut who = vec![None; places::seats(first, self.bs(first)).len()];
        for (&on, seat) in self.eng.seats.iter().filter(|(_, seat)| seat.first == first) {
            if let On::Own(of) = seat.of
                && let Some(who) = who.get_mut(of)
            {
                *who = who.or(self.riders(on).first().copied());
            }
        }
        who
    }

    /// A player clicks a block at the point `at`: they sit down on the free seat nearest to it.
    /// False for a block without one.
    pub(super) fn sit_where_clicked(&mut self, id: i32, p: P, at: [f64; 3]) -> bool {
        if !registry().is_custom(self.bs(p)) {
            return false;
        }
        let first = self.first_place(p);
        let seats = places::seats(first, self.bs(first));
        if seats.is_empty() {
            return false;
        }
        let who = self.on_seats(first);
        let far = |i: &usize| (0..3).map(|a| (seats[*i].at[a] - at[a]).powi(2)).sum::<f64>();
        let free = (0..seats.len()).filter(|&i| who[i].is_none_or(|w| w == id));
        let Some(seat) = free.min_by(|a, b| far(a).total_cmp(&far(b))) else { return false };
        who[seat] == Some(id) || self.sit(id, first, On::Own(seat), seats[seat], false)
    }

    fn sit(&mut self, id: i32, first: P, seat: On, places::Seat { at, yaw }: places::Seat, force: bool) -> bool {
        // (An interaction of no size: nobody sees or hits it, and unlike a display that shows nothing it is
        // there for Bedrock players, too.)
        let mut nothing = crate::nbt::Compound::new();
        for side in ["width", "height"] {
            nothing.insert(side, crate::nbt::Tag::Float(0.0));
        }
        let Some(on) = self.summon_nbt("interaction", at, &nothing) else { return false };
        if let Some(e) = self.mobs.list.get_mut(&on) {
            e.unsaved = true;
        }
        self.eng.seats.insert(on, Seat { first, of: seat, left: false });
        if self.start_riding(id, on, force) {
            self.faces_from_seat(id, yaw);
            return true;
        }
        self.eng.seats.remove(&on);
        self.remove_with_passengers(on);
        false
    }

    /// Whoever has sat down looks where the seat does, straight ahead.
    fn faces_from_seat(&mut self, id: i32, yaw: f32) {
        if let Some(p) = self.players.get_mut(&id) {
            p.faces([yaw, 0.0]);
            p.send(Event::Turned { pos: p.snap.pos, by: [yaw, 0.0], rel: [false; 2] });
            self.any_moved = true;
        } else {
            self.turn_ent(id, [yaw, 0.0]);
            if let Some(m) = self.mobs.list.get_mut(&id) {
                m.body_yaw = yaw;
            }
        }
    }

    /// Seats nobody sits on any more go, and those whose block is not there.
    pub(super) fn seats_tick(&mut self) {
        if self.eng.seats.is_empty() {
            return;
        }
        for (on, Seat { first, of: seat, left }) in self.eng.seats.clone() {
            let there = self.mobs.list.get(&on).is_some_and(|m| !m.removed);
            let block = self.world.loaded_block(first[0], first[1], first[2]);
            let stands = block.is_none_or(|b| match seat {
                On::Own(seat) => seat < places::seats(first, b).len(),
                On::Any(sat_on, _) => sat_on.is_none_or(|was| registry().block_index(was) == registry().block_index(b)),
            });
            let taken = there && !self.riders(on).is_empty();
            if taken && stands {
                continue;
            }
            if taken {
                self.eject_passengers(on);
            }
            // (It goes a tick after they got up, so that players' games are told of that first.)
            if there && !left {
                self.eng.seats.get_mut(&on).unwrap().left = true;
                continue;
            }
            if there {
                self.remove_with_passengers(on);
            }
            self.eng.seats.remove(&on);
        }
    }

    /// Where someone of this size and one of these poses stands who gets up from a seat: before
    /// the block, beside it, behind it or on it. None: that is no seat.
    pub(super) fn beside_seat(&self, on: i32, poses: &[(f64, f64, i32)]) -> Option<([f64; 3], Option<i32>)> {
        let Seat { first, of, .. } = *self.eng.seats.get(&on)?;
        let sat = self.mobs.list.get(&on)?.pos;
        let [x, y, z] = sat.map(|v| v.floor() as i32);
        let state = self.bs(first);
        let taken = match places::of(state) {
            Some(w) => self.pieces(w, first).into_iter().map(|(at, _)| at).collect(),
            None => vec![first],
        };
        let front = match (of, registry().prop(state, "facing")) {
            (On::Any(_, yaw), _) => [[0, 1], [-1, 0], [0, -1], [1, 0]][((yaw / 90.0).round() as i32).rem_euclid(4) as usize],
            (_, Some("east")) => [1, 0],
            (_, Some("south")) => [0, 1],
            (_, Some("west")) => [-1, 0],
            _ => [0, -1],
        };
        let [fx, fz] = front;
        let world = self.world.clone();
        let region = Region::new(&world);
        // (Who sat on the ground stands up there.)
        if matches!(of, On::Any(..))
            && let Some(&(_, _, pose)) = poses.iter().find(|&&(w, h, _)| ride::can_dismount_to(&region, &Aabb::at(sat, w, h)))
        {
            return Some((sat, Some(pose)));
        }
        let free = |[x, y, z]: P, &(w, h, pose): &(f64, f64, i32)| {
            let floor = ride::block_floor_height(&region, x, y, z);
            let at = [x as f64 + 0.5, y as f64 + floor, z as f64 + 0.5];
            (ride::floor_valid(floor) && ride::can_dismount_to(&region, &Aabb::at(at, w, h))).then_some((at, Some(pose)))
        };
        let ways = [[fx, fz], [-fz, fx], [fz, -fx], [-fx, -fz]];
        let out = |[dx, dz]: &[i32; 2]| (1..=3).map(|n| (n, [x + dx * n, y, z + dz * n])).find(|(_, at)| !taken.contains(at));
        let mut beside: Vec<(i32, P)> = ways.iter().filter_map(out).collect();
        // (Before it if they can, and else where the way is shortest.)
        beside[1..].sort_by_key(|(steps, _)| *steps);
        for pose in poses {
            for dy in [0, -1, 1] {
                if let Some(to) = beside.iter().find_map(|&(_, [x, y, z])| free([x, y + dy, z], pose)) {
                    return Some(to);
                }
            }
        }
        let top = taken.iter().filter(|at| at[0] == x && at[2] == z).map(|at| at[1]).max().unwrap_or(y);
        let over = poses.iter().find_map(|pose| free([x, top + 1, z], pose));
        Some(over.unwrap_or(([x as f64 + 0.5, top as f64 + 1.0, z as f64 + 0.5], None)))
    }

    // ---------- what plugins ask for ----------

    pub(super) fn plug_whole_block(&mut self, pos: pl::BlockPos) -> Vec<pl::BlockPos> {
        let Ok(at) = self.plug_block(pos) else { return vec![pos] };
        let dim = game_dim(pos.dimension);
        self.all_places(at).into_iter().map(|p| api_pos(p, dim)).collect()
    }

    fn is_here(&self, id: i32) -> bool {
        match self.players.get(&id) {
            Some(p) => p.snap.dim == self.dim(),
            None => self.mobs.list.get(&id).is_some_and(|m| !m.removed) || self.entities.contains_key(&id),
        }
    }

    pub(super) fn plug_sit_down(&mut self, id: i32, pos: pl::BlockPos, seat: u32) -> Result<(), String> {
        let at = self.plug_block(pos)?;
        let first = self.first_place(at);
        let seats = places::seats(first, self.bs(first));
        let point = *seats.get(seat as usize).ok_or_else(|| format!("that block has {} seats", seats.len()))?;
        if !self.is_here(id) {
            return Err("no such entity in the block's dimension".into());
        }
        match self.on_seats(first)[seat as usize] {
            Some(who) if who == id => Ok(()),
            Some(_) => Err("somebody sits there".into()),
            None if self.sit(id, first, On::Own(seat as usize), point, true) => Ok(()),
            None => Err("they cannot sit down".into()),
        }
    }

    /// Sit somebody down at a point of this level, looking that way.
    pub(super) fn sit_anywhere(&mut self, id: i32, at: [f64; 3], yaw: f32) -> Result<(), String> {
        if !self.is_here(id) {
            return Err("no such entity in that dimension".into());
        }
        let on = super::plugin_poses::under(at);
        let block = Some(self.bs(on)).filter(|&b| !crate::data::behavior::air(b));
        if self.sit(id, on, On::Any(block, yaw), places::Seat { at, yaw }, true) { Ok(()) } else { Err("they cannot sit down".into()) }
    }

    pub(super) fn plug_sitters(&mut self, pos: pl::BlockPos) -> Vec<Option<i32>> {
        let Ok(at) = self.plug_block(pos) else { return Vec::new() };
        let first = self.first_place(at);
        self.on_seats(first)
    }

    /// `set-block` of a plugin at a place of a block that takes several, or with one: it is there as
    /// a whole or not at all. None: neither is one.
    pub(super) fn plug_set_whole(&mut self, at: P, state: u16) -> Option<Result<(), String>> {
        let old = places::of(self.bs(at));
        if let Some(old) = old.filter(|old| old.goes_with(state) != Some(old.part)) {
            self.clear_whole(old, old.first(at));
        }
        let all = self.whole_changes(at, state)?;
        if let Some((p, _)) = all.iter().find(|(p, _)| !self.in_height(p[1]) || !self.world.is_loaded(ChunkPos::of_block(p[0], p[2]))) {
            return Some(Err(format!("{} {} {}, which it needs too, is outside the world or not loaded", p[0], p[1], p[2])));
        }
        Some(if self.put_whole(&all, fl::ALL) { Ok(()) } else { Err("a plugin keeps a place it needs as it is".into()) })
    }

    /// What `state` says of being a piece of a block, for the change of the block next to it at
    /// `npos`: false when that was another piece of it, and is not any more.
    pub(super) fn whole_holds(&self, state: u16, p: P, npos: P, nstate: u16) -> bool {
        if !registry().info(state).has(flag::WHOLE) {
            return true;
        }
        let Some(w) = places::of(state) else { return true };
        w.all(w.first(p)).enumerate().all(|(part, (at, _))| at != npos || w.goes_with(nstate) == Some(part))
    }
}
