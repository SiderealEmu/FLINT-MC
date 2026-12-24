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
//! These entities have their turns among the mobs' (`turns.rs`).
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

/// What the ticks of light entities need besides the entity: made once for all of a tick.
pub(in crate::game::sim) struct LightPass {
    world: Arc<World>,
    near: Near,
    /// Some mobs are solid to others (boats and the like stop items and orbs).
    solids: bool,
    room: Vec<Aabb>,
    gone: Vec<i32>,
}

impl LightPass {
    /// Whether there is anything solid among the mobs.
    pub(super) fn solids(&self) -> bool {
        self.solids
    }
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
            self.broadcast(Event::EntityHeld(snap));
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
        self.scores_mob_gone(id, e.uuid, !self.no_teams());
        let Some(r) = e.ride.as_mut() else { return Some(e) };
        for p in std::mem::take(&mut r.passengers) {
            if self.vehicle_of(p) != Some(id) {
                continue;
            }
            self.get_off(p, Some(e.pos));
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

    /// `ticks`: there are any whose turns come.
    pub(super) fn light_pass(&self, ticks: bool) -> LightPass {
        LightPass {
            world: self.world.clone(),
            near: Near::default(),
            solids: ticks && self.mobs.list.values().any(|m| m.solid),
            room: Vec::new(),
            gone: Vec::new(),
        }
    }

    /// The light entities whose turns come this tick, in the order they came into the world.
    pub(super) fn lights_to_tick(&mut self) -> Vec<i32> {
        if self.entities.is_empty() {
            return Vec::new();
        }
        self.settle_stacks();
        self.ticking_entities()
    }

    /// One tick of one light entity: `Entity.commonTick`, then the `tick` of its type.
    pub(super) fn tick_light(&mut self, id: i32, pass: &mut LightPass) {
        self.simple_portals(&[id]);
        let Some(e) = self.entities.get_mut(&id) else { return };
        if e.invulnerable_time > 0 {
            e.invulnerable_time -= 1;
        }
        e.ticks = e.ticks.wrapping_add(1);
        // (Water, gravity and the like change its speed by much less than a block.)
        let (vel, way) = (e.vel, e.bb().inflate(1.0, 1.0, 1.0));
        self.in_room(id, vel, way, pass, |s, room| match s.entities[&id].body {
            Body::Falling(_) => s.tick_falling_block(id, room),
            Body::Tnt(_) => s.tick_tnt(id, room),
            Body::Item { .. } => s.tick_item(id, room),
            Body::Xp { .. } => s.tick_orb(id, room),
        });
    }

    /// Runs `f` with what is around a light entity on its way by `d` from `from`.
    fn in_room(&mut self, id: i32, d: [f64; 3], from: Aabb, pass: &mut LightPass, f: impl FnOnce(&mut Sim, &mut Room)) {
        let mut solids = Vec::new();
        if pass.solids {
            // `Entity.canCollideWith`: a boat does not stop what is in the same stack.
            let root = self.root_vehicle(id);
            solids.extend(self.solids_in_box(&super::around::around_move(&from, d)).into_iter().filter(|s| s.0 != root).map(|s| s.1));
        }
        // The solid structures of plugins stop it too.
        if !self.mobs.moving.is_empty() {
            let area = super::around::around_move(&from, d);
            self.ships().iter().for_each(|s| s.boxes(&area, &mut solids));
        }
        let mut room = Room { v: Live(&pass.world, &pass.near), solids: &solids, boxes: &mut pass.room, gone: &mut pass.gone };
        f(self, &mut room);
    }

    /// The same for one that something moves by `d` outside of its own tick.
    pub(super) fn with_room(&mut self, id: i32, d: [f64; 3], f: impl FnOnce(&mut Sim, &mut Room)) {
        let Some(e) = self.entities.get(&id) else { return };
        let from = e.bb();
        let mut pass = self.light_pass(false);
        pass.solids = true;
        self.in_room(id, d, from, &mut pass, f);
        if !pass.gone.is_empty() {
            self.broadcast(Event::EntitiesRemoved(pass.gone));
        }
    }

    /// After the turns: clients hear who went away unannounced (picked up by another, too old,
    /// out of the world), and now and then where the others are.
    pub(super) fn lights_ticked(&mut self, pass: LightPass) {
        let tick = self.tick;
        let mut moved = Vec::new();
        for e in self.entities.still_mut() {
            let id = e.listed.id;
            // (Riders go where their mount goes.)
            if matches!(e.body, Body::Falling(_) | Body::Tnt(_)) || e.rides() {
                continue;
            }
            // Clients simulate entity motion themselves; send corrections once a second
            // (vanilla's update interval for items and orbs is 20 ticks).
            if (tick as i64 + id as i64) % 20 == 0 {
                let dp = (0..3).map(|a| (e.pos[a] - e.sent_pos[a]).abs()).fold(0.0, f64::max);
                let dv = (0..3).map(|a| (e.vel[a] - e.sent_vel[a]).abs()).fold(0.0, f64::max);
                if dp > 1e-3 || dv > 1e-3 {
                    e.sent_pos = e.pos;
                    e.sent_vel = e.vel;
                    moved.push((id, e.pos, e.vel));
                }
            }
        }
        if !pass.gone.is_empty() {
            self.broadcast(Event::EntitiesRemoved(pass.gone));
        }
        if !moved.is_empty() {
            moved.sort_unstable_by_key(|m| m.0);
            self.broadcast(Event::EntitiesMoved(moved));
        }
        self.settle_stacks();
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
