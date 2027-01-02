//! Riding: who sits on whom (vanilla `Entity.startRiding`/`stopRiding`,
//! `ServerLevel.tickPassenger`, `positionRider`, `LivingEntity.dismountVehicle`,
//! `ServerPlayer.startRiding`, `PlayerList` saving a player's mount as `RootVehicle`).
//!
//! Mobs keep `vehicle` and `passengers` (the first passenger steers when it can); players
//! keep `vehicle`; items, orbs, falling blocks and lit TNT ride and carry too (`Ride` in
//! sim/stacks.rs). Passengers tick after what they ride and are then put on their seats.
//! The seat geometry is `mob::ride`. Packets: Java SET_PASSENGERS comes from the vehicle's
//! tracker; Bedrock links come from the same update.

use super::gameevent::GameCtx;
use super::turns::Turns;
use super::*;
use crate::game::gameevent::GameEvent;
use crate::game::collide::Who;
use crate::game::mob::free_spot::{around, free_spot};
use crate::game::mob::view::Region;
use crate::game::mob::kinds::animal::ItemRef;
use crate::game::mob::types_gen::id as ty;
use crate::game::mob::{self, Mob, MobType, ride};
use crate::nbt::Want;
use smallvec::SmallVec;

/// Who sits on each mount, and where (`seat_offsets`), by the mount's id.
pub(super) type Mounts = rustc_hash::FxHashMap<i32, (Arc<[i32]>, Arc<[[f32; 3]]>)>;

/// `Entity.boardingCooldown` after getting off.
const BOARDING_COOLDOWN: i32 = 60;

static FISHING_ROD: ItemRef = ItemRef::new("fishing_rod");

impl Sim {
    /// What an entity rides.
    pub(crate) fn vehicle_of(&self, id: i32) -> Option<i32> {
        if let Some(p) = self.players.get_near(&id) {
            return p.vehicle;
        }
        if let Some(m) = self.mobs.list.get(&id) {
            return m.vehicle;
        }
        self.entities.get(&id)?.ride.as_ref()?.vehicle
    }

    /// The passengers of an entity, the steering one first (players have none).
    pub(crate) fn passengers_of(&self, id: i32) -> Vec<i32> {
        self.riders(id).to_vec()
    }

    /// The same, to look at.
    pub(super) fn riders(&self, id: i32) -> &[i32] {
        match self.mobs.list.get(&id) {
            Some(m) => &m.passengers,
            None => self.entities.get(&id).and_then(|e| e.ride.as_ref()).map_or(&[], |r| &r.passengers),
        }
    }

    /// Whether `vehicle` is there and still carries `rider`.
    pub(super) fn carries(&self, vehicle: i32, rider: i32) -> bool {
        !self.mobs.list.get(&vehicle).is_some_and(|v| v.removed) && self.riders(vehicle).contains(&rider)
    }

    /// The bottom of the stack an entity is in (`getRootVehicle`).
    pub(crate) fn root_vehicle(&self, id: i32) -> i32 {
        let mut cur = id;
        let mut hops = 0;
        while let Some(v) = self.vehicle_of(cur) {
            cur = v;
            hops += 1;
            if hops > 64 {
                break;
            }
        }
        cur
    }

    /// Everything riding an entity, directly or not (`getIndirectPassengers`), depth first.
    pub(crate) fn indirect_passengers(&self, id: i32) -> Vec<i32> {
        let mut out = Vec::new();
        let mut stack: Vec<i32> = self.passengers_of(id).into_iter().rev().collect();
        while let Some(p) = stack.pop() {
            if out.contains(&p) {
                continue;
            }
            out.push(p);
            stack.extend(self.passengers_of(p).into_iter().rev());
        }
        out
    }

    /// `Entity.startRiding(vehicle, force, true)`: `passenger` gets on `vehicle` (anything but
    /// a player). Without `force` the passenger must be able to ride (not sneaking, no
    /// boarding cooldown) and the vehicle must have room. Returns whether it got on.
    pub(crate) fn start_riding(&mut self, passenger: i32, vehicle: i32, force: bool) -> bool {
        self.get_on(passenger, vehicle, force, true)
    }

    /// `start_riding`; `heard`: sculk hears it and it counts for advancements (not when a stack
    /// comes into the world as it was saved, or arrives in another dimension).
    pub(super) fn get_on(&mut self, passenger: i32, mut vehicle: i32, force: bool, heard: bool) -> bool {
        // `Piglin.startRiding`: a baby getting on a hoglin sits on top of whoever rides it already,
        // at most three high.
        let is = |id: i32, ty: u16| self.mobs.list.get(&id).filter(|m| m.ty == ty);
        if is(vehicle, ty::HOGLIN).is_some() && is(passenger, ty::PIGLIN).is_some_and(|m| m.is_baby()) {
            for _ in 0..2 {
                vehicle = self.riders(vehicle).first().copied().unwrap_or(vehicle);
            }
        }
        [passenger, vehicle].into_iter().for_each(|id| self.stand_for_itself(id));
        let is_player = self.players.contains_key(&passenger);
        let light = self.entities.contains_key(&passenger);
        if !is_player && !light && !self.mobs.list.get(&passenger).is_some_and(|m| !m.removed) {
            return false;
        }
        let takes = match self.mobs.list.get(&vehicle) {
            Some(v) => !v.removed && v.b.could_accept_passenger(v) && v.t.has(MobType::SAVE),
            None => self.entities.contains_key(&vehicle),
        };
        if !takes || self.vehicle_of(passenger) == Some(vehicle) {
            return false;
        }
        // No loops: the vehicle must not be the passenger or anything riding it.
        let mut cur = Some(vehicle);
        let mut hops = 0;
        while let Some(c) = cur {
            if c == passenger || hops > 64 {
                return false;
            }
            cur = self.vehicle_of(c);
            hops += 1;
        }
        if !force {
            let can_ride = match self.players.get(&passenger) {
                Some(p) => !p.env.sneaking && p.boarding_cooldown <= 0,
                None => light || self.mobs.list.get(&passenger).is_some_and(|m| m.boarding_cooldown <= 0 && m.b.can_ride(m)),
            };
            let room = self.mobs.list.get(&vehicle).map_or_else(|| self.riders(vehicle).is_empty(), |v| v.b.can_add_passenger(v));
            if !can_ride || !room {
                return false;
            }
        }
        if heard && !self.plugin_mount(passenger, vehicle) {
            return false;
        }
        if self.vehicle_of(passenger).is_some() {
            self.stop_riding(passenger);
        }
        // setPose(STANDING), then addPassenger: a player goes first unless a player already is.
        let first_is_player = self.riders(vehicle).first().is_some_and(|f| self.players.contains_key(f));
        let in_boat = self.mobs.list.get(&vehicle).is_some_and(|v| mob::vehicle::boat::is_boat(v.ty));
        if let Some(p) = self.players.get_mut(&passenger) {
            p.vehicle = Some(vehicle);
            p.stance.pose = crate::game::stance::pose::STANDING;
        } else if let Some(m) = self.mobs.list.get_mut(&passenger) {
            m.vehicle = Some(vehicle);
            m.in_boat = in_boat;
            m.data.set_riding(true);
            m.set_pose(mob::data::pose::STANDING);
            m.ai.nav.stop();
        } else {
            self.light_on(passenger, vehicle);
        }
        self.edit_riders(vehicle, |list| if is_player && !first_is_player { list.insert(0, passenger) } else { list.push(passenger) });
        self.update_controller(vehicle);
        self.ghast_riders(vehicle, true);
        // `AbstractHorse.addPassenger`: whoever gets on looks where the mount does
        // (`getViewYRot(0)`: its head, before this tick). (Java clients turn themselves as well; a Bedrock player keeps looking where they did.)
        if let Some((yaw, pitch)) = self.mobs.list.get(&vehicle).filter(|v| v.t.is_a(mob::types_gen::base::ABSTRACTHORSE)).map(|v| (v.old_look[0], v.old_look[1])) {
            if let Some(p) = self.players.get_mut(&passenger) {
                if p.snap.bedrock.is_none() {
                    (p.snap.pos.yaw, p.snap.pos.pitch) = (yaw, pitch);
                }
            } else if let Some(m) = self.mobs.list.get_mut(&passenger) {
                (m.yaw, m.pitch) = (yaw, pitch);
            }
        }
        if heard {
            if let Some(at) = self.entity_position(vehicle) {
                self.game_event(GameEvent::EntityMount, at, GameCtx::by(passenger));
            }
            // Every player riding the vehicle, at any depth, started riding (advancements): still
            // where they were.
            for r in self.indirect_passengers(vehicle) {
                if self.players.contains_key(&r) {
                    self.adv_player(r, super::commands::triggers::kind::STARTED_RIDING);
                }
            }
            if self.vehicle_of(passenger) != Some(vehicle) {
                return true;
            }
        }
        // ServerPlayer.startRiding: on the seat now, and the client is told where. Others get
        // there with their first turn as a rider.
        if is_player {
            self.face_in_boat(vehicle, passenger);
            if let Some(pos) = self.seat_position(vehicle, passenger)
                && let Some(p) = self.players.get_mut(&passenger)
            {
                let mut np = p.snap.pos;
                (np.x, np.y, np.z) = (pos[0], pos[1], pos[2]);
                p.snap.pos = np;
                p.melee.server_vel = [0.0; 3];
                p.end_fall();
                p.moved = true;
                // The client goes on facing where it does.
                p.send(Event::TeleportBy { pos: np, by: Pos { yaw: 0.0, pitch: 0.0, ..np }, rel: super::commands::KEEP_TURN });
                self.any_moved = true;
            }
            self.tell_rider(passenger, vehicle);
        }
        // BDS 1.26.71: getting on is heard, whoever does it (on what is there already: not the
        // riders something came into the world with); Java's server makes no sound.
        if let Some(v) = self.mobs.list.get(&vehicle).filter(|v| v.tracker.ticks > 0 && !v.silent) {
            self.broadcast(Event::ActorSound { id: vehicle, pos: v.pos, name: "mount", entity: v.t.bedrock });
        }
        // `Mob.startRiding`: a mob that climbs onto something lets go of its lead.
        if self.mobs.list.get(&passenger).is_some_and(|m| m.t.is_a(mob::types_gen::base::MOB) && m.leash.is_some_and(|l| l.holder().is_some())) {
            self.leash_drop(passenger, true);
        }
        true
    }

    /// `ConversionType.SINGLE`: a mob that came in place of another gets on what that one rode, and
    /// whoever sat first on the old one gets on the new one.
    pub(super) fn take_seats(&mut self, id: i32, rider: Option<i32>, mount: Option<i32>) {
        if let Some(rider) = rider {
            if let Some(m) = self.mobs.list.get_mut(&rider) {
                m.boarding_cooldown = 0;
            }
            self.start_riding(rider, id, false);
        }
        let Some(mount) = mount else { return };
        let Some(m) = self.mobs.list.get_mut(&id) else { return };
        // (Being led comes after it got on, and gets it off again: `setLeashedTo`.)
        let lead = m.rare_mut().and_then(|r| r.leash.take());
        if m.boarding_cooldown != 0 {
            m.boarding_cooldown = 0;
        }
        self.get_on(id, mount, false, false);
        if let Some(lead) = lead
            && let Some(m) = self.mobs.list.get_mut(&id)
        {
            mob::leash::attach(m, lead);
            self.stop_riding(id);
            // (All that before anybody sees it.)
            if let Some(m) = self.mobs.list.get_mut(&id) {
                m.tracker.base = m.pos;
            }
        }
    }

    /// Put what rides an entity (and what rides that) on its seat now.
    pub(crate) fn reseat_riders_of(&mut self, id: i32) {
        let mut stack = vec![id];
        let mut hops = 0;
        while let Some(v) = stack.pop() {
            hops += 1;
            if hops > 256 {
                break;
            }
            for p in self.passengers_of(v) {
                let Some(pos) = self.seat_position(v, p) else { continue };
                if let Some(m) = self.mobs.list.get_mut(&p) {
                    mob::decor::seated(m, pos);
                    m.old_pos = m.pos;
                } else if let Some(e) = self.entities.get_mut(&p) {
                    e.pos = pos;
                } else {
                    continue;
                }
                stack.push(p);
            }
        }
    }

    /// `stopRiding` (with `LivingEntity.dismountVehicle`): get off and step down beside the
    /// vehicle, or on top of it.
    pub(crate) fn stop_riding(&mut self, id: i32) {
        self.get_off(id, None);
    }

    /// `stop_riding`; `gone`: where the vehicle was when it went, if it is a light entity
    /// that is out of the world already.
    pub(super) fn get_off(&mut self, id: i32, gone: Option<[f64; 3]>) {
        let Some(vehicle) = self.vehicle_of(id) else { return };
        self.plugin_dismount(id, vehicle);
        // removeVehicle / removePassenger.
        let removed = if let Some(p) = self.players.get_mut(&id) {
            // Player.removeVehicle: players have no boarding cooldown.
            p.vehicle = None;
            p.boarding_cooldown = 0;
            false
        } else if let Some(m) = self.mobs.list.get_mut(&id) {
            m.vehicle = None;
            m.in_boat = false;
            m.dry_below = None;
            m.data.set_riding(false);
            m.boarding_cooldown = BOARDING_COOLDOWN;
            // Only the living step down (the dying, too): boats, carts and the like stay where they are.
            m.removed || !m.t.has(MobType::LIVING)
        } else {
            // Nothing that is not living steps down: it stays where it is.
            self.light_off(id);
            true
        };
        self.left(vehicle, id, gone);
        if removed {
            return;
        }
        let to = match gone {
            Some(at) => self.spot_for_rider(id, at[1]).map(|to| (to, None)),
            None => self.dismount_location(vehicle, id),
        };
        if let Some((pos, pose)) = to {
            if self.players.contains_key(&id) {
                // Entity.dismountTo -> ServerPlayer.teleportTo.
                self.teleport_ent(id, pos, None);
            } else if let Some(m) = self.mobs.list.get_mut(&id) {
                if let Some(pose) = pose {
                    m.set_pose(pose);
                }
                m.pos = pos;
                m.old_pos = pos;
                mob::kinds::shulker::placed(m);
            }
        }
    }

    /// `removeVehicle`: off the vehicle where it stands, without stepping down (going to
    /// another dimension, dying, leaving the game).
    pub(crate) fn remove_vehicle(&mut self, id: i32) {
        let Some(vehicle) = self.vehicle_of(id) else { return };
        if let Some(p) = self.players.get_mut(&id) {
            p.vehicle = None;
            p.boarding_cooldown = 0;
        } else if let Some(m) = self.mobs.list.get_mut(&id) {
            m.vehicle = None;
            m.in_boat = false;
            m.dry_below = None;
            m.data.set_riding(false);
            m.boarding_cooldown = BOARDING_COOLDOWN;
        } else {
            self.light_off(id);
        }
        self.left(vehicle, id, None);
    }

    /// A dead player's body is taken out of the world (`Entity.setRemoved`): it gets off where
    /// it is.
    pub(super) fn body_off_its_seat(&mut self, id: i32) {
        let Some(p) = self.players.get(&id).filter(|p| p.vehicle.is_some()) else { return };
        let at = p.feet();
        self.remove_vehicle(id);
        self.teleport_ent(id, at, None);
    }

    /// `removePassenger` and the end of `removeVehicle`: `id` is off `vehicle`.
    fn left(&mut self, vehicle: i32, id: i32, gone: Option<[f64; 3]>) {
        self.edit_riders(vehicle, |list| list.retain(|&p| p != id));
        self.tell_rider(id, vehicle);
        self.update_controller(vehicle);
        self.passenger_left(vehicle);
        // A Bedrock player held its shield up because it sat.
        if let Some(sneaking) = self.players.get(&id).map(|p| p.env.sneaking) {
            self.bedrock_shield_sneak(id, sneaking);
        }
        if self.mobs.list.contains_key(&id) || self.players.contains_key(&id) || self.entities.contains_key(&id) {
            if let Some(at) = gone.or_else(|| self.entity_position(vehicle)) {
                self.game_event(GameEvent::EntityDismount, at, GameCtx::by(id));
            }
        }
    }

    /// `ejectPassengers`: everyone gets off (last first).
    pub(crate) fn eject_passengers(&mut self, vehicle: i32) {
        for p in self.passengers_of(vehicle).into_iter().rev() {
            self.stop_riding(p);
        }
    }

    /// `ejectPassengers` in the middle of the vehicle's turn: it was `at` then, and may have moved on.
    pub(super) fn eject_at(&mut self, vehicle: i32, at: [f64; 3]) {
        let Some(now) = self.mobs.list.get_mut(&vehicle).map(|m| std::mem::replace(&mut m.pos, at)) else { return };
        self.eject_passengers(vehicle);
        if let Some(m) = self.mobs.list.get_mut(&vehicle) {
            m.pos = now;
            if let Some(c) = mob::vehicle::minecart::cart_mut(m) {
                c.threw = None;
            }
        }
    }

    /// `AbstractBoat.modifyPassengerFluidInteractionBox`: water and lava touch who sits in a
    /// boat only above the boat's sides, as long as the boat is not under water itself.
    pub(super) fn dry_below(&self, vehicle: i32) -> Option<f64> {
        let v = self.mobs.list.get(&vehicle)?;
        let b = mob::vehicle::boat::boat(v)?;
        (!b.under_water()).then(|| v.bb().max[1])
    }

    /// `Entity.setRemoved`: if `id` has just gone, it leaves its seat and whoever rides it gets
    /// off. (A cart that has its turn later in the tick rolls as an empty one.)
    pub(super) fn riders_off_the_gone(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get(&id).filter(|m| m.removed) else { return };
        let (rides, ridden) = (m.vehicle.is_some(), !m.passengers.is_empty());
        if rides {
            self.stop_riding(id);
        }
        if ridden {
            for p in self.passengers_of(id) {
                self.stop_riding(p);
            }
        }
    }

    /// `Entity.setRemoved` of mobs: whoever rides one that is going gets off.
    pub(super) fn eject_from_removed(&mut self) {
        let going: Vec<i32> = self.mobs.list.seen_of_busy(|id, m, going| {
            if m.removed && !m.passengers.is_empty() {
                going.push(id);
            }
        });
        for v in going {
            for p in self.passengers_of(v) {
                if self.vehicle_of(p) == Some(v) {
                    self.stop_riding(p);
                }
            }
        }
    }

    /// Who steers the living mount a player rides, asked again: it may hang on what they hold
    /// now (a carrot on a stick).
    pub(super) fn refresh_steering(&mut self, player: i32) {
        let Some(v) = self.players.get(&player).and_then(|p| p.vehicle) else { return };
        if self.mobs.list.get(&v).is_some_and(|m| m.t.has(MobType::LIVING)) {
            self.update_controller(v);
        }
    }

    /// `FoodOnAStickItem.use`: a carrot or warped fungus on a stick spurs on the pig or
    /// strider its holder steers; worn out by it, it is a fishing rod again.
    pub(super) fn use_food_on_a_stick(&mut self, id: i32, hand: u8) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let stack = p.inv.slots[slot].clone();
        let (ty, wear) = match stack.info().name {
            "carrot_on_a_stick" => (mob::types_gen::id::PIG, 7),
            "warped_fungus_on_a_stick" => (mob::types_gen::id::STRIDER, 1),
            _ => return false,
        };
        self.refresh_steering(id);
        let mount = self.controlled_vehicle(id).and_then(|v| self.mobs.list.get_mut(&v)).filter(|m| m.ty == ty);
        if !mount.is_some_and(|m| mob::steer::boost(m)) {
            self.award_item_stat(id, crate::game::stats::USED, stack.id, 1);
            return true;
        }
        let Some(p) = self.players.get_mut(&id) else { return true };
        if p.gamemode != 1 {
            super::damage_item(p, slot, wear);
            if p.inv.slots[slot].is_empty() {
                let mut rod = ItemStack { id: FISHING_ROD.id(), count: 1, components: stack.components };
                rod.set_damage(0);
                p.inv.set(slot, rod);
            }
        }
        self.swing_server(id);
        true
    }

    /// `getControllingPassenger` for mobs: the first passenger steers when it is a mob with AI
    /// (players steer only vehicles that let them).
    pub(super) fn update_controller(&mut self, vehicle: i32) {
        let first = self.mobs.list.get(&vehicle).and_then(|v| v.passengers.first().copied());
        // Mob.getControllingPassenger: the first passenger if it is a mob (with AI or not, but no
        // slime: `canControlVehicle`) and
        // the vehicle has AI.
        let mob_rider = first.and_then(|f| self.mobs.list.get(&f)).is_some_and(|m| !mob::types::is(m.ty, "non_controlling_rider"));
        let player_rider = first.is_some_and(|f| self.players.contains_key(&f));
        let hands = first.and_then(|f| self.players.get(&f)).map_or([0; 2], |p| [p.inv.held().id, p.inv.slots[inventory::OFFHAND].id]);
        if let Some(v) = self.mobs.list.get_mut(&vehicle) {
            // AbstractBoat.getControllingPassenger: a player in the first seat steers, and
            // the player's client moves the vehicle.
            if player_rider && v.b.player_controlled(v, hands) {
                v.controller = first;
                v.controlled_by_mob = false;
                if v.t.has(MobType::LIVING) && v.steer.is_none() {
                    v.steer = Some(Box::default());
                }
                return;
            }
            v.steer = None;
            let steers = mob_rider && !v.no_ai && v.t.has(MobType::LIVING);
            v.controller = if steers { first } else { None };
            v.controlled_by_mob = steers;
        }
    }

    /// `HappyGhast.addPassenger` and `removePassenger`: the goggles go down with its first
    /// rider and up with its last, and it stops holding still for riders to fly it.
    pub(super) fn ghast_riders(&mut self, vehicle: i32, joined: bool) {
        use mob::kinds::happy_ghast as ghast;
        let Some(g) = self.mobs.list.get(&vehicle).filter(|g| g.ty == mob::types_gen::id::HAPPY_GHAST) else { return };
        let deck = ghast::deck(g);
        // `scanPlayerAboveGhast`
        let above = self.players.values().filter(|p| p.gamemode != 3).any(|p| {
            let (mut root, mut at) = (p.vehicle, [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z]);
            let mut ghast_below = false;
            while let Some(v) = root.and_then(|r| self.mobs.list.get(&r)) {
                (root, at, ghast_below) = (v.vehicle, v.pos, v.ty == mob::types_gen::id::HAPPY_GHAST);
            }
            !ghast_below && ghast::contains(&deck, at)
        });
        let heard = g.passengers.len() == joined as usize && !g.silent;
        let (java, bedrock) = if joined { ("entity.happy_ghast.harness_goggles_down", "attach") } else { ("entity.happy_ghast.harness_goggles_up", "detach") };
        let (pos, entity, baby) = (g.pos, g.t.bedrock, g.is_baby());
        if heard {
            self.broadcast(Event::MobSound { java, bedrock, pos, volume: 1.0, pitch: 1.0, source: 6, entity, baby, block: 0 });
        }
        if let Some(g) = self.mobs.list.get_mut(&vehicle) {
            ghast::riders_changed(g, joined, above);
        }
        self.update_controller(vehicle);
    }

    /// Where a passenger sits on its vehicle now (`positionRider`).
    pub(super) fn seat_position(&self, vehicle: i32, passenger: i32) -> Option<[f64; 3]> {
        let index = self.riders(vehicle).iter().position(|&p| p == passenger)?;
        let v = self.mobs.list.get(&vehicle);
        let light = self.entities.get(&vehicle);
        let (point, who) = if let Some(p) = self.players.get(&passenger) {
            (ride::rotate(ride::player_vehicle(p.scale()), p.snap.pos.yaw), mob::types_gen::id::PLAYER)
        } else if let Some(m) = self.mobs.list.get(&passenger) {
            let width = v.map_or_else(|| light.map_or(0.0, |e| e.size()), |v| v.width());
            (m.b.vehicle_point(m, width), m.ty)
        } else {
            // Items and the like sit on their feet.
            ([0.0; 3], mob::types_gen::id::PLAYER)
        };
        match v {
            Some(v) => Some(ride::riding_position_of(v, index, point, who)),
            // `getDefaultPassengerAttachmentPoint`: everything on an item and the like sits on
            // top of it, in the middle.
            None => light.map(|e| [e.pos[0] - point[0], e.pos[1] + e.size() - point[1], e.pos[2] - point[2]]),
        }
    }

    /// Where someone goes who gets up from the seat of a plugin block. None: that is no such seat.
    fn off_the_seat(&self, vehicle: i32, passenger: i32) -> Option<([f64; 3], Option<i32>)> {
        if !self.eng.seats.contains_key(&vehicle) {
            return None;
        }
        if let Some(p) = self.players.get(&passenger) {
            let poses = ride::PLAYER_POSES.map(|(w, h, pose)| (w * p.scale() as f64, h * p.scale() as f64, pose));
            return self.beside_seat(vehicle, &poses).map(|(at, _)| (at, None));
        }
        let m = self.mobs.list.get(&passenger)?;
        self.beside_seat(vehicle, &[(m.width(), m.height(), mob::data::pose::STANDING)])
    }

    /// `LivingEntity.dismountVehicle`'s target (and the pose a player gets off in). None when
    /// the passenger stays where it is.
    fn dismount_location(&self, vehicle: i32, passenger: i32) -> Option<([f64; 3], Option<i32>)> {
        let (pw, ph, pyaw) = if let Some(p) = self.players.get(&passenger) {
            (p.width(), p.height(), p.snap.pos.yaw)
        } else {
            let m = self.mobs.list.get(&passenger)?;
            (m.width(), m.height(), m.yaw)
        };
        let (at, removed) = match (self.entities.get(&vehicle), self.mobs.list.get(&vehicle)) {
            (Some(e), _) => (e.pos, false),
            // (`ConversionType.SPLIT_ON_DEATH`: off a cube before it is gone.)
            (_, Some(v)) => (v.pos, v.removed && !(v.health <= 0.0 && v.b.splits(v))),
            _ => return None,
        };
        if let Some(beside) = self.off_the_seat(vehicle, passenger) {
            return Some(beside);
        }
        let [bx, by, bz] = at.map(|c| c.floor() as i32);
        let in_portal = || crate::data::items::tags().block("portals").is_some_and(|t| t.contains(registry().block_index(self.world.get_block(bx, by, bz))));
        if removed || in_portal() {
            return self.spot_for_rider(passenger, at[1]).map(|to| (to, None));
        }
        if let Some(e) = self.entities.get(&vehicle) {
            return Some(([e.pos[0], e.pos[1] + e.size(), e.pos[2]], None));
        }
        let v = self.mobs.list.get(&vehicle)?;
        let world = self.world.clone();
        let region = Region::new(&world);
        let poses: Vec<(f64, f64, i32)> = match self.players.get(&passenger) {
            Some(p) => ride::PLAYER_POSES.map(|(w, h, pose)| (w * p.scale() as f64, h * p.scale() as f64, pose)).to_vec(),
            None => vec![(pw, ph, mob::data::pose::STANDING)],
        };
        // Vehicles with their own way off (boats: the side the passenger faces).
        if let Some((pos, pose)) = v.b.dismount_to(v, &region, pyaw, pw, &poses) {
            return Some((pos, if self.players.contains_key(&passenger) { None } else { pose }));
        }
        if !v.b.dismount_beside(v) {
            return Some((ride::dismount_on_top(v), None));
        }
        let (pos, pose) = ride::dismount_beside(&region, v, &poses);
        // Players keep their own pose (the client picks crouching or swimming to fit).
        Some((pos, if self.players.contains_key(&passenger) { None } else { pose }))
    }

    /// Where a player who rides would step down to now.
    pub(super) fn steps_down_to(&self, id: i32) -> Option<[f64; 3]> {
        self.dismount_location(self.vehicle_of(id)?, id).map(|(to, _)| to)
    }

    /// Where a passenger ends up whose vehicle is gone or in a portal
    /// (`LivingEntity.dismountVehicle`): where it is, but not below the vehicle's feet, or
    /// the nearest place where it is clear of the blocks, half its own size away at most.
    fn spot_for_rider(&self, passenger: i32, feet: f64) -> Option<[f64; 3]> {
        let (pos, w, h, who) = match (self.players.get(&passenger), self.mobs.list.get(&passenger)) {
            (Some(p), _) => (p.feet(), p.width(), p.height(), Who::player(p)),
            (_, Some(m)) => (m.pos, m.width(), m.height(), Who::mob(m)),
            _ => return None,
        };
        let to = [pos[0], pos[1].max(feet), pos[2]];
        if w > 4.0 || h > 4.0 {
            return Some(to);
        }
        let center = [to[0], to[1] + h / 2.0, to[2]];
        let size = [w, h, w];
        let spot = free_spot(&Region::new(&self.world), &who, &around(center, size), center, size);
        Some(spot.map_or(to, |c| [c[0], c[1] - h / 2.0, c[2]]))
    }

    /// The turns of displays and the like (`is_inert`) that ride `vehicle` one after the other,
    /// from place `at` of its riders on: how many had theirs. A model may have hundreds of them. They
    /// only grow older and go where their seats are, so for them nobody else is looked at.
    pub(super) fn parts_ride(&mut self, vehicle: i32, riders: &[i32], at: usize, t: &Turns) -> usize {
        let Some(v) = self.mobs.list.get(&vehicle).filter(|v| !v.b.turns_rider_body(v)) else { return 0 };
        let mut parts: SmallVec<[(i32, [f64; 3], bool, bool); 16]> = SmallVec::new();
        for (seat, id) in riders.iter().enumerate().skip(at) {
            let Some(m) = self.mobs.list.get(id).filter(|m| mob::decor::display::is_inert(m.ty, m.t.base)) else { break };
            let rides = v.passengers.get(seat) == Some(id) && m.vehicle == Some(vehicle) && !m.removed;
            if !rides || !m.passengers.is_empty() || m.portal.inside.is_some() || v.b.rider_yaw(v, m).is_some() {
                break;
            }
            let pos = ride::riding_position_of(v, seat, m.b.vehicle_point(m, v.width()), m.ty);
            let stays = m.pos == pos && m.tracker.base == pos && m.vel == [0.0; 3];
            parts.push((*id, pos, stays, t.awake.at(&t.region, m.pos)));
        }
        for &(id, pos, stays, awake) in &parts {
            let m = if stays { self.mobs.list.secretly_one(id) } else { self.mobs.list.get_mut(&id) };
            let Some(m) = m else { continue };
            if awake {
                m.vel = [0.0; 3];
                mob::tick::grow_older(m);
            }
            if !stays {
                (m.pos, m.tracker.base) = (pos, pos);
            }
        }
        parts.len()
    }

    /// `ServerLevel.tickPassenger`: the turn of one who rides `vehicle`, right after that
    /// one's: it ticks and is put on its seat. Players who sneak get off. False: it had none.
    pub(super) fn rider_turn(&mut self, vehicle: i32, passenger: i32, t: &mut Turns) -> bool {
        let light = self.entities.contains_key(&passenger);
        let here = self.players.dim;
        let exists = light || self.players.get(&passenger).is_some_and(|p| p.snap.dim == here) || self.mobs.list.contains_key(&passenger);
        if !exists || self.vehicle_of(passenger) != Some(vehicle) {
            // Gone from this level (or riding something else now): drop the stale seat.
            self.edit_riders(vehicle, |list| list.retain(|&p| p != passenger));
            self.update_controller(vehicle);
            return false;
        }
        if let Some(p) = self.players.get(&passenger) {
            // Player.rideTick: sneaking gets off. The dead stay on till their body goes
            // (`body_off_its_seat`).
            if p.laid_to_rest() {
                self.remove_vehicle(passenger);
                return false;
            }
            if p.env.sneaking {
                t.asks.off(passenger, p.level_place().0, vehicle);
                self.stop_riding(passenger);
                return false;
            }
            // `Entity.rideTick`: no motion of its own.
            if let Some(p) = self.players.get_mut(&passenger) {
                p.melee.server_vel = [0.0; 3];
            }
            if t.asks.ridden(passenger) {
                self.asked_in_turn(passenger, t);
                if self.vehicle_of(passenger) != Some(vehicle) {
                    return true;
                }
            }
        } else if self.mobs.list.get(&passenger).is_some_and(|m| m.removed) {
            self.stop_riding(passenger);
            return false;
        } else if self.entity_position(passenger).is_some_and(|at| t.awake.at(&t.region, at)) {
            // Entity.rideTick: no motion of its own, a normal tick, then the seat.
            let dry_below = self.dry_below(vehicle);
            if let Some(m) = self.mobs.list.get_mut(&passenger) {
                m.vel = [0.0; 3];
                if m.dry_below != dry_below {
                    m.dry_below = dry_below;
                }
            } else if let Some(e) = self.entities.get_mut(&passenger) {
                e.vel = [0.0; 3];
                if let Some(r) = e.ride.as_mut() {
                    r.dry_below = dry_below;
                }
            }
            self.tick_entity(passenger, t);
            if self.vehicle_of(passenger) != Some(vehicle) {
                return true;
            }
        }
        let Some(pos) = self.seat_position(vehicle, passenger) else { return true };
        let ride_stat = self.mobs.list.get(&vehicle).and_then(|v| super::stats::riding_stat(v));
        let mut ridden = None;
        if let Some(p) = self.players.get_mut(&passenger) {
            if [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z] != pos {
                // `ServerPlayer.checkRidingStatistics`: the way ridden, by kind of vehicle.
                let d = [pos[0] - p.snap.pos.x, pos[1] - p.snap.pos.y, pos[2] - p.snap.pos.z];
                ridden = ride_stat.map(|stat| (stat, ((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() as f32 * 100.0).round() as i32));
                (p.snap.pos.x, p.snap.pos.y, p.snap.pos.z) = (pos[0], pos[1], pos[2]);
                p.moved = true;
                self.any_moved = true;
            }
            p.end_fall();
            if let Some((stat, n)) = ridden {
                self.award_stat(passenger, stat, n);
            }
            self.face_in_boat(vehicle, passenger);
        } else if let Some(e) = self.entities.get_mut(&passenger) {
            e.pos = pos;
        } else if let Some(m) = self.mobs.list.get_mut(&passenger) {
            mob::decor::seated(m, pos);
            if m.t.has(mob::MobType::LIVING) {
                m.fall_distance = 0.0;
            }
            // Chicken.positionRider, AbstractHorse.positionRider: the rider turns its body with the chicken; then
            // AbstractSkeleton.rideTick: a skeleton steering its mount turns with it.
            let skeleton = m.t.is_a(mob::types_gen::base::ABSTRACTSKELETON);
            let turn = self.mobs.list.get(&vehicle).filter(|v| {
                v.b.turns_rider_body(v)
                    || (skeleton && v.t.is_a(mob::types_gen::base::PATHFINDERMOB) && v.controlled_by_mob && v.controller == Some(passenger))
            });
            if let Some(yaw) = turn.map(|v| v.body_yaw) {
                let m = self.mobs.list.get_mut(&passenger).unwrap();
                m.body_yaw = yaw;
            }
            // AbstractBoat.positionRider -> clampRotation: a mob in a boat faces the way
            // the boat does (animals in a full boat sideways), its head within reach.
            let turned = self.mobs.list.get(&vehicle).zip(self.mobs.list.get(&passenger)).and_then(|(v, m)| v.b.rider_yaw(v, m));
            if let Some(yaw) = turned {
                let m = self.mobs.list.get_mut(&passenger).unwrap();
                m.body_yaw = yaw;
                if m.t.is_a(mob::types_gen::base::MOB) {
                    m.yaw = yaw;
                    // Mob.clampHeadRotationToBody
                    let max = m.b.max_head_y_rot(m) as f32;
                    let delta = mob::wrap_degrees(m.body_yaw - m.head_yaw);
                    m.head_yaw = m.head_yaw + delta - delta.clamp(-max, max);
                } else {
                    // Armor stands and mannequins look where they like, but not behind.
                    let delta = mob::wrap_degrees(m.yaw - yaw);
                    m.yaw += delta.clamp(-105.0, 105.0) - delta;
                }
            }
        }
        true
    }

    /// `AbstractBoat.clampRotation` for a player: who sits in a boat cannot look behind. (A
    /// Bedrock client keeps to the rules of its own.)
    fn face_in_boat(&mut self, vehicle: i32, player: i32) {
        let Some(boat) = self.mobs.list.get(&vehicle).filter(|v| mob::vehicle::boat::is_boat(v.ty)).map(|v| v.yaw) else { return };
        let Some(p) = self.players.get_mut(&player).filter(|p| p.snap.edition == Edition::Java) else { return };
        let delta = mob::wrap_degrees(p.snap.pos.yaw - boat);
        if delta.abs() > 105.0 {
            p.snap.pos.yaw += delta.clamp(-105.0, 105.0) - delta;
            p.moved = true;
            self.any_moved = true;
        }
    }

    /// Players whose mount does not know of them get off.
    pub(super) fn riders_over(&mut self) {
        let mut riding: Vec<i32> = self.players.values().filter(|p| p.vehicle.is_some()).map(|p| p.snap.id).collect();
        riding.retain(|&id| self.vehicle_of(id).is_some_and(|v| !self.riders(v).contains(&id)));
        for id in riding {
            self.remove_vehicle(id);
        }
    }

    /// Where each passenger of a mob sits on it, in the mob's own frame (seat minus the
    /// passenger's attachment point, both unrotated): Bedrock seat offsets.
    pub(super) fn seat_offsets(&self, vehicle: i32) -> Vec<[f32; 3]> {
        let Some(v) = self.mobs.list.get(&vehicle) else { return Vec::new() };
        v.passengers
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let who = self.mobs.list.get(p).map_or(mob::types_gen::id::PLAYER, |m| m.ty);
                let seat = ride::rotate(v.b.seat_for(v, i, who), -v.yaw);
                let point = match self.mobs.list.get(p) {
                    Some(m) => ride::rotate(m.b.vehicle_point(m, v.width()), -m.yaw),
                    None if self.entities.contains_key(p) => [0.0; 3],
                    None => ride::player_vehicle(self.players.get(p).map_or(1.0, |p| p.scale())),
                };
                // (Turning there and back leaves a trace of either sign where there was nothing.)
                [0, 1, 2].map(|k| Some((seat[k] - point[k]) as f32).filter(|v| v.abs() >= 1e-3).unwrap_or(0.0))
            })
            .collect()
    }

    /// Fill in the riding parts of spawns the tracker made (they need the other mobs of the
    /// stack). `mounts` is for all that is shown at the same moment.
    pub(super) fn fill_riding(&self, shown: &mut [mob::track::MobSpawn], mounts: &mut Mounts) {
        let mut on = |v: i32| mounts.entry(v).or_insert_with(|| (self.passengers_shown(v).into(), self.seat_offsets(v).into())).clone();
        for s in shown {
            if !s.passengers.is_empty() {
                s.seats = on(s.id).1.to_vec();
            }
            if let Some(v) = s.vehicle {
                (s.vehicle_passengers, s.vehicle_seats) = on(v);
            }
        }
    }

    // ---------- saving ----------

    /// A mob's saved form with the mobs riding it under `Passengers` (vanilla
    /// `saveWithoutId`; players are never saved with their mount).
    pub(crate) fn save_with_passengers(&self, id: i32) -> Option<crate::nbt::Compound> {
        let mut c = self.save_tree(id, 0, Want::ALL)?;
        // (Who sits on a block comes back beside it: what they sit on is not saved.)
        if let Some((at, _)) = self.vehicle_of(id).and_then(|v| self.off_the_seat(v, id)) {
            c.insert("Pos", crate::nbt::Tag::List(6, at.iter().map(|&x| crate::nbt::Tag::Double(x)).collect()));
        }
        Some(c)
    }

    /// The same, as far as somebody asks for it.
    pub(crate) fn save_some(&self, id: i32, want: Want) -> Option<crate::nbt::Compound> {
        self.save_tree(id, 0, want)
    }

    fn save_tree(&self, id: i32, depth: u32, want: Want) -> Option<crate::nbt::Compound> {
        if depth > 0 && self.unsaved(id) {
            return None;
        }
        let (mut c, pos, vehicle) = match self.mobs.list.get(&id) {
            Some(m) if m.removed || depth > 0 && !m.t.has(MobType::SAVE) => return None,
            Some(m) => (mob::save::save_some(m, self.plugins.running(), want), m.pos, m.vehicle),
            None => (self.light_nbt(id, want)?, self.light_ent(id)?.pos, self.vehicle_of(id)),
        };
        // `saveWithoutId`: a passenger's saved place is its vehicle's, at its own height.
        if want.has("Pos")
            && let Some(v) = vehicle.and_then(|v| self.entity_position(v))
        {
            c.insert("Pos", crate::nbt::Tag::List(6, [v[0], pos[1], v[2]].iter().map(|&x| crate::nbt::Tag::Double(x)).collect()));
        }
        if depth < 64 && want.has("Passengers") {
            // `saveAsPassenger`: passengers that are gone or of a type that is not saved drop out.
            let list: Vec<crate::nbt::Tag> = self.riders(id).iter().filter_map(|&p| self.save_tree(p, depth + 1, Want::ALL)).map(crate::nbt::Tag::Compound).collect();
            if !list.is_empty() {
                c.insert("Passengers", crate::nbt::Tag::List(10, list));
            }
        }
        Some(c)
    }

    /// Whether an entity is the bottom of its stack as far as saving goes (one whose vehicle
    /// is missing counts as one, so it is never lost, and so does one on a vehicle that is not saved).
    pub(super) fn saves_as_root(&self, id: i32) -> bool {
        self.vehicle_of(id).is_none_or(|v| !self.carries(v, id) || self.unsaved(v))
    }

    /// Take a saved stack out of the world: the entity and everything riding it (not players,
    /// who get off).
    pub(crate) fn remove_with_passengers(&mut self, id: i32) {
        let mut gone = Vec::new();
        for p in self.indirect_passengers(id).into_iter().chain([id]) {
            if let Some(m) = self.mobs.list.get_mut(&p) {
                m.removed = true;
                // Saved, not destroyed: scores and teams stay (commands/scores.rs).
                self.mobs.saved_away.insert(p);
            } else if let Some(pl) = self.players.get_mut(&p) {
                pl.vehicle = None;
            } else if self.entities.remove(&p).is_some() {
                gone.push(p);
            }
        }
        if !gone.is_empty() {
            self.item_index.0 = u64::MAX;
            self.broadcast(Event::EntitiesRemoved(gone));
        }
    }

    /// Bring a saved entity and what rides it into the world (vanilla
    /// `EntityType.loadEntityRecursive`). Returns the bottom one's id.
    pub(crate) fn load_with_passengers(&mut self, c: &crate::nbt::Compound) -> Option<i32> {
        self.load_tree(c, 0, None, &mut |_, _| {})
    }

    /// `load_with_passengers`, with `f` adjusting each mob (and seeing its saved form) before
    /// it joins the world. `at`: where every one of them starts (/summon and spawners).
    pub(crate) fn load_tree(&mut self, c: &crate::nbt::Compound, depth: u32, at: Option<[f64; 3]>, f: &mut dyn FnMut(&mut Mob, &crate::nbt::Compound)) -> Option<i32> {
        let id = if super::entity_save::kind_of(c).is_some() {
            self.load_simple(c, at)?
        } else {
            let id = self.alloc_id();
            let mut m = mob::save::load(self.with_owner(c).as_ref().unwrap_or(c), id)?;
            self.owned_by_player(&mut m);
            f(&mut m, c);
            if self.mobs.list.by_uuid(m.uuid).is_some() {
                return None; // already in the world (vanilla refuses duplicate UUIDs too)
            }
            self.add_mob(m)
        };
        self.load_riders(id, c, depth, at, f);
        Some(id)
    }

    /// What the saved form `c` of the entity `id` has under `Passengers` comes into the world
    /// and gets on.
    pub(super) fn load_riders(&mut self, id: i32, c: &crate::nbt::Compound, depth: u32, at: Option<[f64; 3]>, f: &mut dyn FnMut(&mut Mob, &crate::nbt::Compound)) {
        self.team_of_data(id, c);
        let Some(list) = c.list("Passengers").filter(|_| depth < 64) else { return };
        for t in list.to_vec() {
            let Some(pc) = t.as_compound() else { continue };
            // A rider saved without a place starts where its mount is.
            let at = at.or_else(|| if pc.get("Pos").is_none() { self.entity_position(id) } else { None });
            if let Some(p) = self.load_tree(pc, depth + 1, at, f) {
                self.seat_or_drop(p, id);
            }
        }
    }

    /// A saved passenger gets on what it was saved with. What cannot be ridden (a marker) comes
    /// alone: vanilla adds only who sits on it.
    pub(super) fn seat_or_drop(&mut self, passenger: i32, vehicle: i32) {
        if !self.get_on(passenger, vehicle, true, false) {
            self.remove_with_passengers(passenger);
        }
    }

    /// `ServerPlayer.saveParentVehicle`: the stack a player rides alone, as saved with them,
    /// the player still on and passengers other than the player included.
    pub(super) fn mount_saved(&self, id: i32) -> Option<crate::nbt::Compound> {
        let attach = self.ent(self.vehicle_of(id)?)?.uuid;
        let root = self.root_vehicle(id);
        if self.unsaved(root) || self.indirect_passengers(root).iter().filter(|p| self.players.contains_key(p)).count() != 1 {
            return None;
        }
        let mut c = crate::nbt::Compound::new();
        c.insert("Attach", mob::save::uuid_tag(attach));
        c.insert("Entity", crate::nbt::Tag::Compound(self.save_with_passengers(root)?));
        Some(c)
    }

    /// `PlayerList.remove`: a player leaving on a mount they ride alone takes the whole stack
    /// with them (saved as `RootVehicle` with the player). Returns that save.
    pub(super) fn take_root_vehicle(&mut self, id: i32) -> Option<crate::nbt::Compound> {
        let attach = self.vehicle_of(id)?;
        let root = self.root_vehicle(id);
        let out = self.mount_saved(id);
        // stopRiding without stepping off (the player is going), then the stack goes.
        if let Some(p) = self.players.get_mut(&id) {
            p.vehicle = None;
        }
        self.edit_riders(attach, |list| list.retain(|&p| p != id));
        self.update_controller(attach);
        if out.is_some() {
            self.remove_with_passengers(root);
        }
        out
    }

    /// A player leaving (or the server stopping): off the mount, which goes with them when they
    /// ride it alone (kept in `Player.root_vehicle` for the save).
    pub(super) fn leave_vehicle_on_quit(&mut self, id: i32) {
        let Some(vehicle) = self.vehicle_of(id) else { return };
        if self.eng.seats.contains_key(&vehicle) {
            // (They come back standing beside it.)
            return self.stop_riding(id);
        }
        let mount = self.take_root_vehicle(id);
        if let Some(p) = self.players.get_mut(&id) {
            p.root_vehicle = mount;
        }
    }

    /// `PlayerList.loadAndSpawnParentVehicle`: a joining player's saved mount comes back and
    /// the player gets on it again.
    pub(super) fn restore_root_vehicle(&mut self, id: i32, c: &crate::nbt::Compound) {
        let Some(entity) = c.compound("Entity") else { return };
        let Some(root) = self.load_with_passengers(entity) else { return };
        let attach = c.get("Attach").and_then(mob::save::uuid_of);
        let mut target = None;
        for e in std::iter::once(root).chain(self.indirect_passengers(root)) {
            if self.ent(e).is_some_and(|m| Some(m.uuid) == attach) {
                target = Some(e);
                break;
            }
        }
        if let Some(t) = target
            && self.get_on(id, t, true, false)
        {
            return;
        }
        log::warn!("Couldn't reattach entity to player");
        self.remove_with_passengers(root);
    }
}
