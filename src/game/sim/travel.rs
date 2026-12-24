//! Entities going somewhere else in one step, in their dimension or in another one (vanilla
//! `Entity.teleport` with a `TeleportTransition`): mobs, boats, carts and projectiles through
//! portals with whatever rides them, dropped items, falling sand and lit TNT, and `/tp`.
//!
//! Something that changes dimension does not move: vanilla saves it, makes a new entity with
//! the same UUID from that on the other side, and drops the old one. So does Flint, because
//! that is what gives mobs their fresh AI, resets what is not saved, and leaves behind what
//! pointed at the old entity (leads tied to it, mobs hunting it). Riders go first, each on
//! its own, and get on again over there. Players keep their id (`Sim::change_dimension`).

use super::portal::{Exit, Rot, Traveller};
use super::update::P;
use super::*;
use crate::game::mob::types_gen::{base, id as ty};
use crate::game::mob::{self, Mob, MobType};
use crate::game::player::PortalKind;
use crate::world::dim::Dim;

/// One angle of the traveller on arrival.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Turn {
    /// Its own, turned by this much (`Relative.Y_ROT`, `X_ROT`).
    By(f32),
    To(f32),
}

impl Turn {
    pub fn is_by(self) -> bool {
        matches!(self, Turn::By(_))
    }

    /// The turn or the angle itself.
    pub fn angle(self) -> f32 {
        match self {
            Turn::By(a) | Turn::To(a) => a,
        }
    }

    /// Within half a turn either way.
    pub fn wrapped(self) -> Turn {
        match self {
            Turn::By(a) => Turn::By(mob::wrap_degrees(a)),
            Turn::To(a) => Turn::To(mob::wrap_degrees(a)),
        }
    }

    /// The angle something at `own` ends up at.
    pub fn of(self, own: f32) -> f32 {
        match self {
            Turn::By(d) => own + d,
            // (Vanilla adds it to nothing, which makes -0 a 0.)
            Turn::To(a) => 0.0 + a,
        }
    }

    /// The same for a rider that faces `off` degrees away from its vehicle
    /// (`calculatePassengerTransition`).
    fn rider(self, off: f32) -> Turn {
        match self {
            Turn::By(d) => Turn::By(d),
            Turn::To(a) => Turn::To(a + off),
        }
    }
}

/// Where a trip puts its portal ticket (`TeleportTransition.PLACE_PORTAL_TICKET`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Hold {
    None,
    /// Where the traveller arrives.
    Here,
    /// At a block of the portal it comes out of.
    At(P),
}

/// `TeleportTransition`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Trip {
    pub dim: Dim,
    pub pos: [f64; 3],
    pub yaw: Turn,
    pub pitch: Turn,
    /// Which parts of its speed it keeps (`Relative.DELTA_X`, `Y`, `Z`).
    pub keep: [bool; 3],
    /// The speed turns with it (`Relative.ROTATE_DELTA`).
    pub swing: bool,
    pub hold: Hold,
    /// The coordinates a player's own client works out from where it is (`Relative.X`, `Y`,
    /// `Z`; `pos` is where they end up all the same).
    pub near: [bool; 3],
    /// Players hear the portal (`PLAY_PORTAL_SOUND`).
    pub sound: bool,
}

impl Trip {
    /// To a place, facing the given way (or as before), standing still.
    pub fn to(dim: Dim, pos: [f64; 3], rot: Option<[f32; 2]>) -> Trip {
        let (yaw, pitch) = rot.map_or((Turn::By(0.0), Turn::By(0.0)), |[y, p]| (Turn::To(y), Turn::To(p)));
        Trip { dim, pos, yaw, pitch, keep: [false; 3], swing: false, hold: Hold::None, near: [false; 3], sound: false }
    }

    /// Out of a portal.
    pub fn out_of(e: &Exit) -> Trip {
        let (yaw, pitch) = match e.rot {
            Rot::Add(d) => (Turn::By(d), Turn::By(0.0)),
            Rot::Yaw(y) => (Turn::To(y), Turn::By(0.0)),
            Rot::Both(y, p) => (Turn::To(y), Turn::To(p)),
        };
        Trip { dim: e.dim, pos: e.pos, yaw, pitch, keep: [true; 3], swing: true, hold: e.portal.map_or(Hold::Here, Hold::At), near: [false; 3], sound: e.sound }
    }

    /// The trip's `Relative` set as its packet has it.
    fn relative(&self) -> u16 {
        let [x, y, z] = self.near;
        let [dx, dy, dz] = self.keep;
        [x, y, z, self.yaw.is_by(), self.pitch.is_by(), dx, dy, dz, self.swing].iter().enumerate().fold(0, |n, (i, &b)| n | (b as u16) << i)
    }

    /// `calculatePassengerTransition`: a rider keeps its place and angle beside the vehicle.
    fn for_rider(&self, vehicle: Place, rider: Place) -> Trip {
        let pos = std::array::from_fn(|a| self.pos[a] + (rider.pos[a] - vehicle.pos[a]));
        Trip { pos, yaw: self.yaw.rider(rider.yaw - vehicle.yaw), pitch: self.pitch.rider(rider.pitch - vehicle.pitch), ..*self }
    }

    /// `PositionMoveRotation.calculateAbsolute`: angles and speed on arrival.
    fn arrive(&self, yaw: f32, pitch: f32, vel: [f64; 3]) -> (f32, f32, [f64; 3]) {
        let (ny, np) = (self.yaw.of(yaw), self.pitch.of(pitch).clamp(-90.0, 90.0));
        let v = if self.swing { swing(vel, pitch - np, yaw - ny) } else { vel };
        (ny, np, std::array::from_fn(|a| if self.keep[a] { v[a] } else { 0.0 }))
    }
}

/// A speed turned by angles in degrees (`Vec3.xRot`, then `yRot`).
fn swing(v: [f64; 3], pitch: f32, yaw: f32) -> [f64; 3] {
    let (c, s) = (mob::cos(pitch.to_radians()) as f64, mob::sin(pitch.to_radians()) as f64);
    let v = [v[0], v[1] * c + v[2] * s, v[2] * c - v[1] * s];
    let (c, s) = (mob::cos(yaw.to_radians()) as f64, mob::sin(yaw.to_radians()) as f64);
    [v[0] * c + v[2] * s, v[1], v[2] * c - v[0] * s]
}

/// Where something is and faces.
#[derive(Clone, Copy)]
struct Place {
    pos: [f64; 3],
    yaw: f32,
    pitch: f32,
}

impl Sim {
    /// `Entity.teleport`: a player, a mob, a boat, an item... of the active level makes a
    /// trip. It gets off what it rides first (not `as_rider` of something that makes the same
    /// trip); its own riders come along. Returns the id it has there: a new one in another
    /// dimension, except for players. None when it can't go.
    pub(super) fn travel(&mut self, id: i32, trip: &Trip, as_rider: bool) -> Option<i32> {
        if self.players.contains_key(&id) {
            return self.travel_player(id, trip, as_rider).then_some(id);
        }
        if self.entities.contains_key(&id) {
            return self.travel_simple(id, trip, as_rider);
        }
        let Some(m) = self.mobs.list.get(&id).filter(|m| !m.removed) else { return None };
        // `AbstractVillager.teleport`: whoever trades with it is left standing.
        if mob::kinds::villager::trading(m).is_some() {
            self.stop_trading(id);
        }
        let sat = self.place_of(id);
        if !as_rider {
            self.stop_riding(id);
        }
        if trip.dim == self.dim() {
            // Steps from where it is count from where it got off.
            let mut trip = *trip;
            if let (Some(sat), Some(now)) = (sat, self.place_of(id)) {
                (0..3).filter(|&a| trip.near[a]).for_each(|a| trip.pos[a] += now.pos[a] - sat.pos[a]);
            }
            self.travel_here(id, &trip, as_rider);
            return Some(id);
        }
        self.travel_away(id, trip)
    }

    fn place_of(&self, id: i32) -> Option<Place> {
        if let Some(p) = self.players.get(&id) {
            let p = p.snap.pos;
            return Some(Place { pos: [p.x, p.y, p.z], yaw: p.yaw, pitch: p.pitch });
        }
        if let Some(e) = self.entities.get(&id) {
            return Some(Place { pos: e.pos, yaw: e.rot[0], pitch: e.rot[1] });
        }
        self.mobs.list.get(&id).map(|m| Place { pos: m.pos, yaw: m.yaw, pitch: m.pitch })
    }

    /// `ServerPlayer.teleport`. Whether the player went.
    fn travel_player(&mut self, id: i32, trip: &Trip, as_rider: bool) -> bool {
        let Some(at) = self.place_of(id).filter(|_| !self.players.get(&id).is_some_and(|p| p.body_gone())) else { return false };
        // (`removeVehicle`: a player does not step down beside it first, so a teleport by some
        // steps counts from the seat.)
        if !as_rider && let Some(vehicle) = self.vehicle_of(id) {
            self.plugin_dismount(id, vehicle);
            self.remove_vehicle(id);
        }
        // `PositionMoveRotation.of`: what of its motion a player keeps is how its client moved last.
        let known = self.known_motion(id);
        let Some(p) = self.players.get_mut(&id) else { return false };
        let (yaw, pitch, vel) = trip.arrive(at.yaw, at.pitch, known);
        p.melee.server_vel = vel;
        let bedrock = p.snap.edition == Edition::Bedrock;
        let back = self.dim();
        if trip.dim != back {
            // `ServerPlayer.teleport` gets a sleeper up first.
            self.wake_up(id);
            let pos = Pos { x: trip.pos[0], y: trip.pos[1], z: trip.pos[2], yaw, pitch, on_ground: false };
            let by = Pos { yaw: trip.yaw.angle(), pitch: trip.pitch.angle(), ..pos };
            self.change_dimension_by(id, trip.dim, pos, (by, trip.relative() & !7), false);
            self.watchers_along(id, trip);
        } else if as_rider && bedrock {
            // The vehicle's seat has them; their client moves with it.
            if let Some(p) = self.players.get_mut(&id) {
                (p.snap.pos.x, p.snap.pos.y, p.snap.pos.z) = (trip.pos[0], trip.pos[1], trip.pos[2]);
                p.end_fall();
                p.moved = true;
                self.any_moved = true;
            }
        } else {
            // (Riders too: what a Java client says of its mount is stale until it has heard of this.)
            self.wake_up(id);
            let d: [f64; 3] = std::array::from_fn(|a| if trip.near[a] { trip.pos[a] - at.pos[a] } else { trip.pos[a] });
            let by = Pos { x: d[0], y: d[1], z: d[2], yaw: trip.yaw.angle(), pitch: trip.pitch.angle(), on_ground: false };
            if let Some(p) = self.players.get_mut(&id) {
                p.snap.pos = Pos { x: trip.pos[0], y: trip.pos[1], z: trip.pos[2], yaw, pitch, on_ground: p.snap.pos.on_ground };
                p.moved = true;
                p.send(Event::TeleportBy { pos: p.snap.pos, by, rel: trip.relative() });
                self.any_moved = true;
            }
        }
        if trip.sound && let Some(p) = self.players.get(&id) {
            p.send(Event::PortalTravel);
        }
        self.enter(trip.dim);
        self.hold(trip, trip.pos);
        self.enter(back);
        true
    }

    /// The portal ticket of a trip, in the level it leads to (the active one).
    fn hold(&mut self, trip: &Trip, at: [f64; 3]) {
        let p = match trip.hold {
            Hold::None => return,
            Hold::Here => at.map(|v| v.floor() as i32),
            Hold::At(p) => p,
        };
        self.place_ticket(super::commands::Ticket::Portal, p);
    }

    /// `Entity.teleportSpectators`: whoever looks through the eyes of something that left
    /// for another dimension goes there too, with their own eyes again.
    fn watchers_along(&mut self, id: i32, trip: &Trip) {
        let mut list: Vec<i32> = self.cmd.cameras.iter().filter(|e| *e.1 == id).map(|e| *e.0).collect();
        list.sort_unstable();
        let here = self.dim();
        for p in list {
            if self.players.get(&p).is_some_and(|p| p.snap.dim == here) {
                self.cmd.cameras.remove(&p);
                self.travel_player(p, trip, false);
                if let Some(p) = self.players.get(&p) {
                    p.send(Event::Cmd(Arc::new(super::command_out::CmdEvent::Camera(p.snap.id))));
                }
            }
        }
    }

    /// `teleportSameDimension` for a mob, with everything on it.
    fn travel_here(&mut self, id: i32, trip: &Trip, as_rider: bool) {
        let Some(at) = self.place_of(id) else { return };
        for r in self.passengers_of(id) {
            if let Some(ra) = self.place_of(r) {
                self.travel(r, &trip.for_rider(at, ra), true);
            }
        }
        let Some(m) = self.mobs.list.get_mut(&id) else { return };
        arrive(m, trip);
        let (all, put) = (mob::track::teleported(m).is_some(), mob::track::put(m));
        let steered = m.controller.filter(|_| !m.controlled_by_mob);
        let pos = m.pos;
        let kind = m.ty;
        // `sendTeleportTransitionToPlayers`: who rides it hears of it at once (and who steers it has its
        // place on their own screen), of some kinds everybody.
        if !as_rider {
            if !all {
                for p in self.indirect_passengers(id).into_iter().filter_map(|r| self.players.get(&r)) {
                    if p.snap.edition == Edition::Java {
                        p.send(Event::MobUpdates(vec![put.clone()].into()));
                    }
                }
            } else {
                self.broadcast(Event::MobUpdates(vec![put].into()));
            }
        }
        self.hold(trip, pos);
        self.pearl_arrived(kind, pos);
        if let Some(p) = steered.filter(|p| self.players.get(p).is_some_and(|p| p.snap.edition != Edition::Java)) {
            self.send_vehicle_pos(p, id);
        }
    }

    /// `teleportCrossDimension`: see the module comment.
    fn travel_away(&mut self, id: i32, trip: &Trip) -> Option<i32> {
        let riders = self.passengers_of(id);
        self.eject_passengers(id);
        let at = self.place_of(id)?;
        let mut along = Vec::new();
        for r in riders {
            if let Some(ra) = self.place_of(r)
                && let Some(n) = self.travel(r, &trip.for_rider(at, ra), true)
            {
                along.push(n);
            }
        }
        let new = self.remake(id, None)?;
        let back = self.dim();
        // `removeAfterChangingDimensions`: it is gone from here without a trace: nothing
        // drops, its scores and team stay with its UUID, and what held it lets go (the new
        // one looks for its holder on the other side).
        self.leash_drop(id, false);
        if let Some(m) = self.mobs.list.get_mut(&id) {
            m.removed = true;
            self.mobs.saved_away.insert(id);
        }
        self.watchers_along(id, trip);
        self.enter(trip.dim);
        let new = self.arrive_in(new, trip);
        for r in along {
            self.get_on(r, new, true, false);
        }
        self.enter(back);
        Some(new)
    }

    /// `Entity.restoreFrom`: a new entity as the old one would be saved, which also keeps
    /// what portals did to it. `flying`: a projectile out of the list while it ticks.
    fn remake(&mut self, id: i32, flying: Option<&Mob>) -> Option<Mob> {
        let new = self.alloc_id();
        let old = match flying {
            Some(m) => m,
            None => &**self.mobs.list.get(&id)?,
        };
        let mut m = mob::save::read(&mob::save::save(old), new)?;
        m.portal = old.portal;
        m.came_as = Some(old.first_reason());
        m.spawn_reason = mob::SpawnReason::Dimension;
        mob::kinds::vex::copy_owner(old, &mut m);
        Some(m)
    }

    /// Put a remade entity into the active level where its trip ends.
    fn arrive_in(&mut self, mut m: Mob, trip: &Trip) -> i32 {
        arrive(&mut m, trip);
        let (kind, pos) = (m.ty, m.pos);
        let id = self.add_mob(m);
        self.hold(trip, pos);
        self.pearl_arrived(kind, pos);
        id
    }

    /// An item, orb, falling block or lit TNT, with everything on it.
    pub(super) fn travel_simple(&mut self, id: i32, trip: &Trip, as_rider: bool) -> Option<i32> {
        let back = self.dim();
        let away = trip.dim != back;
        let mut along = Vec::new();
        if self.mobs.stacked.contains(&id) {
            if !as_rider {
                self.stop_riding(id);
            }
            let (at, riders) = (self.place_of(id)?, self.passengers_of(id));
            if away {
                self.eject_passengers(id);
            }
            for r in riders {
                if let Some(ra) = self.place_of(r)
                    && let Some(n) = self.travel(r, &trip.for_rider(at, ra), true)
                {
                    along.push(n);
                }
            }
        }
        if away && self.cmd.chain.runs() {
            // Commands that run as it stay with the one that was here.
            let old = Entity { ride: None, ..self.entities.get(&id)?.clone() };
            self.keep_gone(id, old);
        }
        let e = self.entities.get_mut(&id)?;
        let (yaw, pitch, vel) = trip.arrive(e.rot[0], e.rot[1], e.vel);
        e.rot = [yaw, pitch];
        e.pos = trip.pos;
        e.sent_pos = trip.pos;
        e.vel = vel;
        e.sent_vel = vel;
        e.moves.clear();
        // (Vanilla makes it anew in the other dimension from what is saved of it.)
        if let Body::Falling(f) = &mut e.body
            && away
        {
            f.start = [0; 3];
        }
        if let Body::Tnt(t) = &mut e.body {
            t.used_portal = true;
        }
        let mut new = id;
        if away {
            // Made anew from its save over there: what isn't saved starts over.
            let mut e = self.entities.remove(&id)?;
            e.ride = None;
            e.ticks = 0;
            e.wet = Default::default();
            (e.support, e.no_blocks, e.no_physics, e.following) = (None, false, false, None);
            e.stuck = [0.0; 3];
            e.track_from_here();
            self.item_index.0 = u64::MAX;
            self.broadcast(Event::EntitiesRemoved(vec![id]));
            self.watchers_along(id, trip);
            new = self.alloc_id();
            self.enter(trip.dim);
            self.entities.insert(new, e);
            self.item_index.0 = u64::MAX;
            self.show_entity(new);
            for r in along {
                self.get_on(r, new, true, false);
            }
        } else {
            if !as_rider {
                self.light_teleported(id);
            }
        }
        self.hold(trip, trip.pos);
        // `ItemEntity.teleport`: it joins the stacks lying where it arrives.
        let mut gone = Vec::new();
        if self.entities.get(&new).is_some_and(|e| e.is_item()) {
            self.merge_item(new, &mut gone);
        }
        if !gone.is_empty() {
            self.broadcast(Event::EntitiesRemoved(gone));
        }
        self.enter(back);
        Some(new)
    }

    // ---------- portals ----------

    /// `Entity.canTeleport` for an entity with these riders: nothing takes a player who has
    /// not seen the credits out of the End.
    fn may_leave(&self, riders: &[i32], to: Dim) -> bool {
        self.dim() != Dim::End || to != Dim::Overworld || !riders.iter().any(|r| self.players.get(r).is_some_and(|p| !seen_credits(p)))
    }

    /// The exit of the portal block `at` for a mob or projectile standing in it, unless a
    /// plugin, a game rule or its riders keep it here.
    fn mob_exit(&mut self, m: &Mob, kind: PortalKind, at: P) -> Option<Trip> {
        if m.ty == ty::ENDER_PEARL {
            // (Its owner may be anywhere.)
            self.reach(None);
        }
        let t = Traveller { pos: m.pos, width: m.width(), height: m.height(), id: m.id, centred: m.t.has(MobType::LIVING) || m.t.is_a(mob::types_gen::base::VEHICLEENTITY), player: None, spectator: false };
        let exit = self.portal_exit(&t, kind, at)?;
        if !self.may_leave(&m.passengers, exit.dim) {
            return None;
        }
        let mut trip = Trip::out_of(&exit);
        if m.ty == ty::ENDER_PEARL {
            // `ThrownEnderpearl.canTeleport`: nor does a pearl leave the End for them.
            let owner = mob::projectile::proj(m).and_then(|p| p.owner);
            if self.dim() == Dim::End && exit.dim == Dim::Overworld && self.players.all().any(|p| Some(p.snap.uuid) == owner && !seen_credits(p)) {
                return None;
            }
            if kind == PortalKind::Gateway {
                // Pearls come out of gateways standing still.
                (trip.yaw, trip.pitch, trip.keep) = (Turn::To(0.0), Turn::To(0.0), [false; 3]);
            }
        }
        Some(trip)
    }

    /// `Action::Gateway`: a mob stands in an end gateway.
    pub(super) fn mob_in_gateway(&mut self, id: i32, at: P) {
        let Some((body, vel)) = self.mobs.list.get(&id).map(|m| (m.bb(), m.vel)) else { return };
        if !self.gateway_admits(at, body, vel) {
            return;
        }
        let first = self.mobs.list.get(&id).and_then(|m| m.passengers.first().copied()).is_some_and(|p| self.players.contains_key(&p));
        if let Some(m) = self.mobs.list.get_mut(&id) {
            mob::portal::enter(m, PortalKind::Gateway, at, first);
        }
    }

    /// `Action::UsePortal`: a mob goes through the portal it stood in. False when it stays
    /// in this level (its tick then goes on).
    pub(super) fn mob_use_portal(&mut self, id: i32, kind: PortalKind, at: P) -> bool {
        if !self.mobs.list.get(&id).is_some_and(|m| !m.removed) || !self.plugin_portal(id, kind) {
            return false;
        }
        // Out of the list for a moment, to look at it while the far side is made ready.
        let Some(m) = self.mobs.list.remove(&id) else { return false };
        let trip = self.mob_exit(&m, kind, at);
        self.mobs.list.insert(id, m);
        let Some(trip) = trip else { return false };
        let away = trip.dim != self.dim();
        self.travel(id, &trip, false).is_some() && away
    }

    /// `Entity.handlePortal` for a projectile, which is out of the mob list while it ticks.
    /// True when it is gone to another dimension.
    pub(super) fn projectile_portal(&mut self, m: &mut Mob) -> bool {
        if m.portal.cooldown > 0 {
            m.portal.cooldown -= 1;
        }
        let Some((kind, at)) = m.portal.inside.take() else { return false };
        if m.removed || !mob::portal::can_use(m, false) {
            return false;
        }
        m.portal.cooldown = mob::portal::delay(m, false);
        let Some(trip) = self.mob_exit(m, kind, at) else { return false };
        if trip.dim == self.dim() {
            arrive(m, &trip);
            if let Some(put) = mob::track::teleported(m) {
                self.broadcast(Event::MobUpdates(vec![put].into()));
            }
            self.hold(&trip, m.pos);
            self.pearl_arrived(m.ty, m.pos);
            return false;
        }
        let Some(new) = self.remake(m.id, Some(m)) else { return false };
        let back = self.dim();
        m.removed = true;
        self.mobs.saved_away.insert(m.id);
        self.watchers_along(m.id, &trip);
        self.enter(trip.dim);
        self.arrive_in(new, &trip);
        self.enter(back);
        true
    }

    /// `Entity.setAsInsidePortal` for an item, orb, falling block or lit TNT.
    pub(super) fn simple_in_portal(&mut self, id: i32, kind: PortalKind, at: P) {
        let Some(e) = self.entities.get(&id) else { return };
        if kind == PortalKind::Gateway && !self.gateway_admits(at, Aabb::at(e.pos, e.size(), e.size()), e.vel) {
            return;
        }
        let Some(e) = self.entities.get_mut(&id) else { return };
        if e.portal.cooldown > 0 {
            e.portal.cooldown = ENTITY_COOLDOWN;
        } else if e.portal.inside.is_none_or(|(k, _)| k != kind) {
            e.portal.inside = Some((kind, at));
        }
    }

    /// `Entity.handlePortal` for an item, orb, falling block or lit TNT. The id it has if it
    /// went through.
    pub(super) fn simple_portal(&mut self, id: i32) -> Option<i32> {
        let e = self.entities.get_mut(&id)?;
        if e.portal.cooldown > 0 {
            e.portal.cooldown -= 1;
        }
        let (kind, at) = e.portal.inside.take()?;
        if e.rides() {
            // `canUsePortal`: what rides goes only where its mount does.
            return None;
        }
        e.portal.cooldown = ENTITY_COOLDOWN;
        if !self.plugin_portal(id, kind) {
            return None;
        }
        let e = self.entities.get(&id)?;
        let size = e.size();
        let t = Traveller { pos: e.pos, width: size, height: size, id, centred: false, player: None, spectator: false };
        let exit = self.portal_exit(&t, kind, at)?;
        if !self.may_leave(self.riders(id), exit.dim) {
            return None;
        }
        self.travel_simple(id, &Trip::out_of(&exit), false)
    }

    /// Items, orbs and lit TNT go through the portals they were in, at the start of the tick.
    /// (Falling blocks do it halfway through theirs: `tick_falling_block`.)
    pub(super) fn simple_portals(&mut self, ids: &[i32]) {
        for &id in ids {
            let Some(e) = self.entities.get_mut(&id).filter(|e| !matches!(e.body, Body::Falling(_))) else { continue };
            if e.portal.inside.is_some() {
                self.simple_portal(id);
            } else if e.portal.cooldown > 0 {
                e.portal.cooldown -= 1;
            }
        }
    }
}

/// `Entity.getDimensionChangingDelay` of everything that is not a mob, a vehicle, a
/// projectile or a player.
pub(super) const ENTITY_COOLDOWN: i32 = 300;

/// `ServerPlayer.seenCredits`.
pub(super) fn seen_credits(p: &Player) -> bool {
    p.extra.flag("seenCredits")
}

/// `Entity.teleportSetPosition`.
fn arrive(m: &mut Mob, trip: &Trip) {
    let (yaw, pitch, vel) = trip.arrive(m.yaw, m.pitch, m.vel);
    m.pos = trip.pos;
    m.old_pos = trip.pos;
    (m.yaw, m.old_yaw, m.head_yaw, m.pitch, m.vel) = (yaw, yaw, yaw, pitch, vel);
    m.moves.clear();
    mob::kinds::shulker::placed(m);
    if m.t.is_a(base::BLOCKATTACHEDENTITY) {
        mob::decor::moved_to(m);
    }
}
