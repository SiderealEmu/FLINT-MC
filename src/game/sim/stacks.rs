//! Items, orbs, falling blocks and lit TNT as riders and as mounts: `/ride`, `Passengers` in a
//! summon (stacks of falling blocks from one command), and anything put on anything else.
//! The rules are vanilla's for every entity (sim/riding.rs has them for mobs and players):
//!
//! - `ServerLevel.tick`: what rides something that is there does not tick by itself. Once the
//!   bottom of a stack has ticked, `tickPassenger` takes its riders, theirs after each. A rider
//!   whose mount is gone gets off when its own turn comes and ticks in the same go.
//! - `Entity.rideTick`: its speed is taken away, it ticks like any other, and is then put on
//!   its seat (`positionRider`): on top of the mount's box, in the middle.
//! - What is not living stays where it was when it gets off.
//!
//! These entities tick before the mobs, all kinds together in the order they came into the
//! world (`tick_lights`), each with what it carries as long as that is light too. What has a
//! mob or player below it, or is one, ticks in `Sim::tick_riders`.
//!
//! Loose ones pay nothing for this: `Mobs::stacked` names the few that ride or carry.

use super::bed::Live;
use super::item_motion::Room;
use super::*;

/// What an item, orb, falling block or lit TNT rides, and what rides it.
#[derive(Clone, Default, Debug)]
pub(super) struct Ride {
    pub vehicle: Option<i32>,
    /// In the order they got on (a player goes first).
    pub passengers: Vec<i32>,
    /// The passengers as clients have them.
    told: Vec<i32>,
    /// Where it was when its seats, or its own, were last told (`Event::SeatsMoved`).
    seat: Option<[f64; 3]>,
    /// In a boat: fluids touch only what is above this (`Sim::dry_below`).
    pub dry_below: Option<f64>,
}

/// What the ticks of light entities need besides the entity: made once for a run of them.
pub(in crate::game::sim) struct Pass {
    world: Arc<World>,
    near: Near,
    /// Boats and the like, which stop items and orbs: the bottom of the stack each is in, and
    /// its box. The boxes again without it.
    solids: Vec<(i32, Aabb)>,
    boxes: Vec<Aabb>,
    room: Vec<Aabb>,
    gone: Vec<i32>,
}

impl Entity {
    /// Whether it sits on something.
    pub(super) fn rides(&self) -> bool {
        self.ride.as_ref().is_some_and(|r| r.vehicle.is_some())
    }
}

impl Sim {
    /// `id` sits on `vehicle` from now on. (The caller puts it on the vehicle's list.)
    pub(super) fn light_on(&mut self, id: i32, vehicle: i32) {
        let Some(e) = self.entities.get_mut(&id) else { return };
        e.ride.get_or_insert_default().vehicle = Some(vehicle);
        self.mobs.stacked.insert(id);
        self.light_held(id);
    }

    /// `id` sits on nothing any more, and stays where it is.
    pub(super) fn light_off(&mut self, id: i32) {
        let Some(r) = self.entities.get_mut(&id).and_then(|e| e.ride.as_mut()) else { return };
        r.vehicle = None;
        r.dry_below = None;
        self.mobs.unseated.push(id);
        self.light_held(id);
    }

    /// Bedrock clients let a rider fall unless they are told that nothing pulls at it.
    fn light_held(&mut self, id: i32) {
        if let Some(e) = self.entities.get(&id) {
            let snap = e.snapshot(id);
            self.broadcast(Event::EntityFlags(snap));
        }
    }

    /// Change the list of who rides `vehicle`.
    pub(super) fn edit_riders(&mut self, vehicle: i32, f: impl FnOnce(&mut Vec<i32>)) {
        if let Some(v) = self.mobs.list.get_mut(&vehicle) {
            f(&mut v.passengers);
        } else if let Some(e) = self.entities.get_mut(&vehicle) {
            f(&mut e.ride.get_or_insert_default().passengers);
            self.mobs.stacked.insert(vehicle);
        }
    }

    /// `Entity.setRemoved` for an item, orb, falling block or lit TNT: it is out of the world,
    /// and whatever rode it gets off. (The caller tells the clients.)
    pub(super) fn remove_light(&mut self, id: i32) -> Option<Entity> {
        let mut e = self.entities.remove(&id)?;
        let Some(r) = e.ride.as_mut() else { return Some(e) };
        for p in std::mem::take(&mut r.passengers) {
            if self.vehicle_of(p) != Some(id) {
                continue;
            }
            self.get_off(p, Some(e.pos));
            // Things tick in the order they came into the world: the turn of an older rider
            // was before its mount's.
            if self.mobs.lights_tick && p < id {
                self.mobs.had_turn.push(p);
            }
        }
        Some(e)
    }

    /// The seats of light entities that are gone are free, and nobody rides one that is.
    pub(super) fn settle_stacks(&mut self) {
        let lost: Vec<i32> = self.mobs.stacked.iter().copied().filter(|id| !self.entities.contains_key(id)).collect();
        if lost.is_empty() {
            return;
        }
        self.mobs.stacked.retain(|id| !lost.contains(id));
        let on_lost = |v: Option<i32>| v.is_some_and(|v| lost.contains(&v));
        let mut off: Vec<i32> = self.mobs.list.values().filter(|m| on_lost(m.vehicle)).map(|m| m.id).collect();
        off.extend(self.players.values().filter(|p| on_lost(p.vehicle)).map(|p| p.snap.id));
        off.extend(self.mobs.stacked.iter().filter(|&&id| on_lost(self.vehicle_of(id))));
        off.sort_unstable();
        for id in off {
            self.stop_riding(id);
        }
        for m in self.mobs.list.still_mut() {
            m.passengers.retain(|p| !lost.contains(p));
        }
        for id in &self.mobs.stacked {
            if let Some(r) = self.entities.get_mut(id).and_then(|e| e.ride.as_mut()) {
                r.passengers.retain(|p| !lost.contains(p));
            }
        }
    }

    fn light_pass(&self) -> Pass {
        let mut solids: Vec<(i32, i32, Aabb)> =
            self.mobs.list.values().filter(|m| m.solid && m.alive()).map(|m| (m.id, self.root_vehicle(m.id), m.bb())).collect();
        solids.sort_unstable_by_key(|s| s.0);
        self.pass_with(solids.into_iter().map(|s| (s.1, s.2)).collect())
    }

    /// The same with these only: the bottoms of the stacks they are in, and their boxes.
    fn pass_with(&self, solids: Vec<(i32, Aabb)>) -> Pass {
        Pass {
            world: self.world.clone(),
            near: Near::default(),
            boxes: solids.iter().map(|s| s.1).collect(),
            solids,
            room: Vec::new(),
            gone: Vec::new(),
        }
    }

    /// The ticks of the light entities `ids`, one after the other: the loose ones, and the
    /// stacks with nothing but light entities at the bottom, as far up as there are only those.
    /// The ones that went away unannounced (picked up by another, too old, out of the world).
    pub(super) fn tick_lights(&mut self, ids: Vec<i32>) -> Vec<i32> {
        self.mobs.stack_ticks.clear();
        if !self.mobs.stacked.is_empty() {
            self.settle_stacks();
            let (stacked, ticks) = (&self.mobs.stacked, &mut self.mobs.stack_ticks);
            ticks.extend(ids.iter().filter(|id| stacked.contains(id)));
        }
        if ids.is_empty() {
            return Vec::new();
        }
        let mut pass = self.light_pass();
        self.mobs.lights_tick = true;
        for &id in &ids {
            if !self.mobs.stacked.contains(&id) {
                self.tick_light(id, &mut pass);
                continue;
            }
            if let Some(v) = self.vehicle_of(id) {
                if self.carries(v, id) {
                    continue;
                }
                self.stop_riding(id);
            }
            self.tick_light(id, &mut pass);
            self.tick_light_riders(id, &ids, &mut pass, 0);
        }
        self.mobs.lights_tick = false;
        pass.gone
    }

    pub(super) fn light_pass_over(&mut self, pass: Pass) {
        if !pass.gone.is_empty() {
            self.broadcast(Event::EntitiesRemoved(pass.gone));
        }
    }

    fn tick_light_riders(&mut self, vehicle: i32, ids: &[i32], pass: &mut Pass, depth: u32) {
        if depth > 64 {
            return;
        }
        for p in self.passengers_of(vehicle) {
            if self.entities.contains_key(&p) && self.vehicle_of(p) == Some(vehicle) && ids.binary_search(&p).is_ok() {
                self.light_ride(vehicle, p, pass);
                self.tick_light_riders(p, ids, pass, depth + 1);
            }
        }
    }

    /// `Entity.rideTick`.
    fn light_ride(&mut self, vehicle: i32, id: i32, pass: &mut Pass) {
        let dry_below = self.dry_below(vehicle);
        let Some(e) = self.entities.get_mut(&id) else { return };
        e.vel = [0.0; 3];
        if let Some(r) = e.ride.as_mut() {
            r.dry_below = dry_below;
        }
        self.tick_light(id, pass);
        if self.vehicle_of(id) == Some(vehicle)
            && let Some(pos) = self.seat_position(vehicle, id)
            && let Some(e) = self.entities.get_mut(&id)
        {
            e.pos = pos;
        }
    }

    /// `ServerLevel.tickPassenger` for a light entity with a mob or player somewhere below it
    /// (`Sim::tick_riders`). `there`: its mount is.
    pub(super) fn light_ride_tick(&mut self, vehicle: i32, id: i32, there: bool, pass: &mut Option<Pass>) {
        let ticks = self.mobs.stack_ticks.binary_search(&id).is_ok();
        if !there {
            self.stop_riding(id);
            // Its own turn is still to come if it is the younger one.
            if ticks && id > vehicle {
                let mut p = pass.take().unwrap_or_else(|| self.light_pass());
                self.tick_light(id, &mut p);
                *pass = Some(p);
            }
        } else if ticks {
            let mut p = pass.take().unwrap_or_else(|| self.light_pass());
            self.light_ride(vehicle, id, &mut p);
            *pass = Some(p);
        }
    }

    /// One tick of one light entity: `Entity.commonTick`, then the `tick` of its type.
    fn tick_light(&mut self, id: i32, pass: &mut Pass) {
        self.simple_portals(&[id]);
        let Some(e) = self.entities.get_mut(&id) else { return };
        if e.invulnerable_time > 0 {
            e.invulnerable_time -= 1;
        }
        e.ticks = e.ticks.wrapping_add(1);
        let d = e.vel;
        self.in_room(id, d, pass, |s, room| match s.entities[&id].body {
            Body::Falling(_) => s.tick_falling_block(id, room),
            Body::Tnt(_) => s.tick_tnt(id, room),
            Body::Item { .. } => s.tick_item(id, room),
            Body::Xp { .. } => s.tick_orb(id, room),
        });
    }

    /// Runs `f` with what is around a light entity that moves by about `d`.
    fn in_room(&mut self, id: i32, d: [f64; 3], pass: &mut Pass, f: impl FnOnce(&mut Sim, &mut Room)) {
        let mut room = Room { v: Live(&pass.world, &pass.near), solids: &pass.boxes, boxes: &mut pass.room, gone: &mut pass.gone };
        // `Entity.canCollideWith`: a boat does not stop what is in the same stack.
        let mut others = Vec::new();
        if !pass.solids.is_empty() && self.entities.get(&id).is_some_and(|e| e.ride.is_some()) {
            let root = self.root_vehicle(id);
            others.extend(pass.solids.iter().filter(|s| s.0 != root).map(|s| s.1));
            room.solids = &others;
        }
        // The solid structures of plugins stop it too.
        let mut ships = Vec::new();
        if !self.mobs.moving.is_empty()
            && let Some(e) = self.entities.get(&id)
        {
            let area = super::around::around_move(&e.bb(), d);
            self.ships().iter().for_each(|s| s.boxes(&area, &mut ships));
            if !ships.is_empty() {
                ships.extend_from_slice(room.solids);
                room.solids = &ships;
            }
        }
        f(self, &mut room);
    }

    /// The same for one that something moves by `d` outside of its own tick.
    pub(super) fn with_room(&mut self, id: i32, d: [f64; 3], f: impl FnOnce(&mut Sim, &mut Room)) {
        let Some(e) = self.entities.get(&id) else { return };
        let mut pass = self.pass_with(self.solids_in_box(&super::around::around_move(&e.bb(), d)));
        self.in_room(id, d, &mut pass, f);
        self.light_pass_over(pass);
    }

    /// The light entities with mobs or players on them, in stacks that `tick_lights` took this
    /// far: `tick_riders` goes on from there.
    pub(super) fn heavy_on_light(&self) -> Vec<i32> {
        let heavy = |p: &i32| !self.entities.contains_key(p);
        let light_below = |mut id: i32| {
            for _ in 0..64 {
                match self.vehicle_of(id) {
                    Some(v) if self.entities.contains_key(&v) => id = v,
                    Some(_) => return false,
                    None => return true,
                }
            }
            true
        };
        self.mobs.stacked.iter().copied().filter(|&id| self.entities.contains_key(&id) && self.riders(id).iter().any(heavy) && light_below(id)).collect()
    }

    /// Tell clients who sits on what now, where seats went and where those are who got off.
    /// (Of what a mob carries, `track_mobs` has told.)
    pub(super) fn tell_stacks(&mut self) {
        if self.mobs.stacked.is_empty() && self.mobs.unseated.is_empty() {
            return;
        }
        self.settle_stacks();
        let (mut lists, mut seats, mut loose) = (Vec::new(), Vec::new(), Vec::new());
        let ids: Vec<i32> = self.mobs.stacked.iter().copied().collect();
        for id in ids {
            let Some(e) = self.entities.get_mut(&id) else { continue };
            let (pos, vel) = (e.pos, e.vel);
            let Some(r) = e.ride.as_mut() else { continue };
            if r.told != r.passengers {
                r.told = r.passengers.clone();
                r.seat = None;
                lists.push(Event::Riders { vehicle: id, riders: r.passengers.clone() });
            }
            if r.vehicle.is_none() && r.passengers.is_empty() {
                e.ride = None;
                self.mobs.stacked.remove(&id);
                continue;
            }
            if r.seat.replace(pos) == Some(pos) {
                continue;
            }
            if r.vehicle.is_some() {
                (e.sent_pos, e.sent_vel) = (pos, vel);
                seats.push((id, pos));
            }
            for &p in self.riders(id) {
                if let Some(m) = self.mobs.list.get(&p) {
                    seats.push((p, m.pos));
                } else if let Some(pl) = self.players.get(&p).filter(|p| p.snap.bedrock.is_some()) {
                    // (Their client has nothing to sit on either.)
                    pl.send(Event::Teleport(pl.snap.pos));
                }
            }
        }
        let mut off = std::mem::take(&mut self.mobs.unseated);
        off.sort_unstable();
        off.dedup();
        for id in off {
            if let Some(e) = self.entities.get_mut(&id).filter(|e| !e.rides()) {
                (e.sent_pos, e.sent_vel) = (e.pos, e.vel);
                loose.push((id, e.pos, e.vel));
            }
        }
        for ev in lists {
            self.broadcast(ev);
        }
        if !seats.is_empty() {
            self.broadcast(Event::SeatsMoved(seats));
        }
        if !loose.is_empty() {
            self.broadcast(Event::EntitiesMoved(loose));
        }
    }

    /// What a client that is shown the light entity `id` hears of its place in a stack: who
    /// rides it, and once more who rides its mount, now that the client has them all.
    pub(super) fn stack_events(&self, id: i32) -> Vec<Event> {
        let Some(r) = self.entities.get(&id).and_then(|e| e.ride.as_ref()) else { return Vec::new() };
        let mut out = Vec::new();
        if !r.passengers.is_empty() {
            out.push(Event::Riders { vehicle: id, riders: r.passengers.clone() });
        }
        if let Some(v) = r.vehicle {
            out.push(Event::Riders { vehicle: v, riders: self.passengers_of(v) });
        }
        out
    }
}
