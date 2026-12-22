//! Boats (and later minecarts) in the simulation: placing them from their items, the moves
//! and paddle strokes of the player steering one (vanilla `BoatItem`,
//! `ServerGamePacketListenerImpl.handleMoveVehicle` / `handlePaddleBoat`), and what the
//! vehicles ask of the world (`mob::Action`s for boarding, throwing passengers out, spilling
//! a chest). The vehicles themselves are `mob::vehicle`.

use super::*;
use crate::game::mob::vehicle::boat::{self, ClientMove};
use crate::game::mob::view::Region;
use crate::game::mob::{self, Mob, SpawnReason};

/// Client moves a boat keeps until its next tick (a client sends one per tick; more than
/// this is a flood).
const MAX_QUEUED_MOVES: usize = 8;

impl Sim {
    /// The boat type an item places (`BoatItem`): boat items are named after their entity.
    pub(super) fn boat_of_item(name: &str) -> Option<u16> {
        if !(name.ends_with("_boat") || name.ends_with("_raft")) {
            return None;
        }
        mob::types::by_name(name).filter(|&t| boat::is_boat(t))
    }

    /// `BoatItem.use`: the boat goes where the player looks (on the first block outline or
    /// fluid within reach), facing the way the player does, unless something is in the way.
    /// `hit` is the spot a Bedrock client says it clicked; Java clients leave the ray to the
    /// server. Returns whether a boat was placed.
    pub(super) fn use_boat_item(&mut self, id: i32, hand: u8, ty: u16, hit: Option<[f64; 3]>) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        if p.dead || p.gamemode == 3 {
            return false;
        }
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let stack = p.inv.slots[slot].clone();
        let creative = p.gamemode == 1;
        let (eye, yaw, pitch) = (p.eye(), p.snap.pos.yaw, p.snap.pos.pitch);
        let pbox = Aabb::at([p.snap.pos.x, p.snap.pos.y, p.snap.pos.z], PLAYER_WIDTH, PLAYER_HEIGHT);
        let world = self.world.clone();
        let region = Region::new(&world);
        // getPlayerPOVHitResult: block interaction range along the view, outlines and fluids.
        let range = if creative { 5.0 } else { 4.5 };
        let view = mob::motion::view_vector(pitch, yaw);
        let at = match hit {
            Some(h) => h,
            None => {
                let to = [eye[0] + view[0] * range, eye[1] + view[1] * range, eye[2] + view[2] * range];
                match mob::view::clip_outline_fluids(&region, eye, to) {
                    Some((point, _)) => point,
                    None => return false,
                }
            }
        };
        // An entity right at the player's eyes takes the click instead (`CAN_BE_PICKED`
        // entities whose box holds the eye position).
        let reach = Aabb {
            min: [pbox.min[0].min(pbox.min[0] + view[0] * 5.0) - 1.0, pbox.min[1].min(pbox.min[1] + view[1] * 5.0) - 1.0, pbox.min[2].min(pbox.min[2] + view[2] * 5.0) - 1.0],
            max: [pbox.max[0].max(pbox.max[0] + view[0] * 5.0) + 1.0, pbox.max[1].max(pbox.max[1] + view[1] * 5.0) + 1.0, pbox.max[2].max(pbox.max[2] + view[2] * 5.0) + 1.0],
        };
        let inside = |b: &Aabb| (0..3).all(|a| eye[a] >= b.min[a] && eye[a] < b.max[a]);
        // isPickable: living entities, vehicles and the like (not items, arrows or orbs).
        let pickable = |m: &Mob| m.t.has(mob::MobType::LIVING) || m.solid || m.t.is_a(mob::types_gen::base::VEHICLEENTITY);
        if self.mobs.list.values().any(|m| !m.removed && m.bb().intersects(&reach) && pickable(m) && inside(&m.bb())) {
            return false;
        }
        if !self.may_interact(id, [at[0].floor() as i32, at[1].floor() as i32, at[2].floor() as i32]) {
            return false;
        }
        let Some(m) = self.boat_from_item(ty, &stack, at, yaw, SpawnReason::SpawnItemUse) else { return false };
        // level.noCollision(boat, box): blocks, and the entities a boat collides with
        // (solid or pushable ones, the player included).
        let bb = m.bb();
        if mob::view::has_collision_for(&region, &crate::game::collide::Who::mob(&m), &bb) {
            return false;
        }
        let blocked_by_player = self.players.values().any(|o| {
            !o.dead && o.gamemode != 3 && Aabb::at([o.snap.pos.x, o.snap.pos.y, o.snap.pos.z], PLAYER_WIDTH, PLAYER_HEIGHT).intersects(&bb)
        });
        let blocked_by_mob = self.mobs.list.values().any(|o| !o.removed && o.alive() && (o.solid || o.b.pushable(o)) && o.bb().intersects(&bb));
        if blocked_by_player || blocked_by_mob {
            return false;
        }
        drop(region);
        self.add_mob(m);
        self.used_stat(id, slot);
        if let Some(p) = self.players.get_mut(&id) {
            if !creative {
                let mut s = p.inv.slots[slot].clone();
                s.shrink(1);
                p.inv.set(slot, s);
            }
        }
        self.broadcast(Event::Swing { id });
        true
    }

    /// The boat an item stack makes (`BoatItem.getBoat`, `PlaceBoatDispenseBehavior`): the
    /// type its `entity_data` names (the item's own boat otherwise), with the item's custom
    /// name and entity data (`EntityType.createDefaultStackConfig`). Not yet in the world.
    fn boat_from_item(&mut self, ty: u16, stack: &ItemStack, at: [f64; 3], yaw: f32, reason: SpawnReason) -> Option<Mob> {
        let data = match stack.component("entity_data") {
            Some(crate::nbt::Tag::Compound(c)) => Some(c.clone()),
            _ => None,
        };
        let ty = match data.as_ref().and_then(|c| c.str("id")) {
            Some(id) => mob::types::by_name(id.strip_prefix("minecraft:").unwrap_or(id)).filter(|&t| boat::is_boat(t))?,
            None => ty,
        };
        let mut m = Mob::new(ty, self.alloc_id(), at, reason);
        if let Some(name) = stack.component("custom_name") {
            m.set_custom_name(Some(Arc::new(name.clone())));
        }
        if let Some(data) = data.filter(|c| c.0.iter().any(|(k, _)| k != "id")) {
            let mut c = mob::save::save(&m);
            for (k, v) in &data.0 {
                if k != "id" {
                    c.insert(k.clone(), v.clone());
                }
            }
            if let Some(mut loaded) = mob::save::load(&c, m.id) {
                loaded.uuid = m.uuid;
                loaded.pos = at;
                loaded.old_pos = at;
                loaded.spawn_reason = reason;
                m = loaded;
            }
        }
        // setYRot: the rotation is kept as given (a dispenser facing east saves 270).
        m.yaw = yaw;
        m.old_yaw = m.yaw;
        m.head_yaw = m.yaw;
        m.body_yaw = m.yaw;
        Some(m)
    }

    /// `PlaceBoatDispenseBehavior`: a dispenser sets a boat on the water in front of it (or
    /// on the water below the air in front), pointing the way the dispenser faces. Returns
    /// whether a boat was placed; otherwise the item is dropped like any other.
    pub(super) fn dispense_boat(&mut self, p: [i32; 3], facing: u8, stack: &ItemStack) -> bool {
        use super::update::{EAST, NORTH, SOUTH, WEST};
        let Some(ty) = Self::boat_of_item(stack.info().name) else { return false };
        let (dx, dy, dz) = place::DIRS[facing as usize];
        let step = [dx, dy, dz];
        let width = mob::types::get(ty).width as f64;
        let just_outside = 0.5625 + width / 2.0;
        let center = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
        let front = [p[0] + step[0], p[1] + step[1], p[2] + step[2]];
        let water = |s: &Self, at: [i32; 3]| mob::fluid::of(s.bs(at)).is_water();
        let y_offset = if water(self, front) {
            1.0
        } else if registry().info(self.bs(front)).has(flag::AIR) && water(self, [front[0], front[1] - 1, front[2]]) {
            0.0
        } else {
            return false;
        };
        let at = [center[0] + step[0] as f64 * just_outside, center[1] + step[1] as f64 * 1.125_f32 as f64 + y_offset, center[2] + step[2] as f64 * just_outside];
        // Direction.toYRot: south 0, west 90, north 180, east 270 (and 270 for up and down,
        // whose horizontal index is -1).
        let yaw = match facing {
            SOUTH => 0.0,
            WEST => 90.0,
            NORTH => 180.0,
            EAST => 270.0,
            _ => 270.0,
        };
        let Some(m) = self.boat_from_item(ty, stack, at, yaw, SpawnReason::Dispenser) else { return false };
        self.add_mob(m);
        true
    }

    /// The vehicle a player steers (`getControlledVehicle`): the bottom of the stack it
    /// rides, when it sits in the first seat of something players drive.
    pub(super) fn controlled_vehicle(&self, id: i32) -> Option<i32> {
        self.players.get(&id)?.vehicle?;
        let root = self.root_vehicle(id);
        let v = self.mobs.list.get(&root)?;
        (root != id && !v.removed && !v.controlled_by_mob && v.controller == Some(id)).then_some(root)
    }

    /// Java `MOVE_VEHICLE` and the vehicle part of Bedrock's `PlayerAuthInput`: the player's
    /// client moved the vehicle it steers. The vehicle checks the move in its next tick.
    pub(super) fn move_vehicle(&mut self, id: i32, pos: [f64; 3], yaw: f32, pitch: f32, on_ground: Option<bool>) {
        if !(pos.iter().all(|v| v.is_finite()) && yaw.is_finite() && pitch.is_finite()) {
            return;
        }
        self.refresh_steering(id);
        let Some(v) = self.controlled_vehicle(id) else { return };
        // clampHorizontal / clampVertical
        let pos = [pos[0].clamp(-3.0e7, 3.0e7), pos[1].clamp(-2.0e7, 2.0e7), pos[2].clamp(-3.0e7, 3.0e7)];
        let Some(m) = self.mobs.list.get_mut(&v) else { return };
        if let Some(b) = boat::boat_mut(m) {
            if b.moves.len() >= MAX_QUEUED_MOVES {
                b.moves.remove(0);
            }
            b.moves.push(ClientMove { player: id, pos, yaw, pitch, on_ground });
            // This client moves the boat itself.
            b.steer = None;
        } else if let Some(s) = m.steer.as_mut() {
            if s.moves.len() >= MAX_QUEUED_MOVES {
                s.moves.remove(0);
            }
            s.moves.push(ClientMove { player: id, pos, yaw, pitch, on_ground });
        }
    }

    /// Java `START_RIDING_JUMP`: the rider let go of the jump key. The mount jumps on its
    /// rider's screen; everyone else hears it and sees it rear (in its next tick).
    pub(super) fn ride_jump(&mut self, id: i32, scale: i32) {
        let Some(v) = self.controlled_vehicle(id) else { return };
        if let Some(s) = self.mobs.list.get_mut(&v).and_then(|m| m.steer.as_mut()) {
            s.jump = Some(scale.clamp(0, 100));
        }
    }

    /// The keys held by a player whose client leaves the boat it steers to the server
    /// (`boat::key` bits): the boat's tick turns and rows by them.
    pub(super) fn steer_boat(&mut self, id: i32, keys: u8) {
        let Some(v) = self.controlled_vehicle(id) else { return };
        if let Some(b) = self.mobs.list.get_mut(&v).and_then(|m| boat::boat_mut(m)) {
            b.steer = Some((id, keys & 15));
            b.moves.clear();
        }
    }

    /// Java `PADDLE_BOAT` and Bedrock's paddling input flags (`handlePaddleBoat`).
    pub(super) fn paddle_boat(&mut self, id: i32, left: bool, right: bool) {
        let Some(v) = self.controlled_vehicle(id) else { return };
        if let Some(m) = self.mobs.list.get_mut(&v).filter(|m| boat::is_boat(m.ty)) {
            boat::set_paddles(m, left, right);
        }
    }

    /// Tell a player where the server has the vehicle it steers (a move was refused).
    pub(super) fn send_vehicle_pos(&self, player: i32, vehicle: i32) {
        let (Some(p), Some(m)) = (self.players.get(&player), self.mobs.list.get(&vehicle)) else { return };
        p.send(Event::VehicleMove { id: vehicle, pos: m.pos, yaw: m.yaw, pitch: m.pitch });
    }

    /// A player opens the chest of the vehicle it clicked or rides
    /// (`ContainerEntity.interactWithContainerVehicle`, `createMenu`): three rows over the
    /// vehicle's slots, titled with the vehicle's name; a loot table fills them first.
    pub(super) fn open_vehicle(&mut self, player: i32, vehicle: i32) {
        let Some(p) = self.players.get(&player) else { return };
        if p.dead {
            return;
        }
        let spectator = p.gamemode == 3;
        let Some(m) = self.mobs.list.get(&vehicle).filter(|m| !m.removed) else { return };
        if m.ty == mob::types_gen::id::COMMAND_BLOCK_MINECART {
            // `MinecartCommandBlock.interact`: only for who may use game master blocks.
            if p.gamemode == 1 && self.cmd.admin.level(p.snap.uuid, &p.snap.name) >= 2 {
                p.send(Event::CommandCartScreen { entity: vehicle });
            }
            return;
        }
        if mob::gear::has_screen(m.ty) {
            // `AbstractHorse.openCustomInventoryScreen`: a tame one, for its rider or while
            // nobody rides it (a camel's opens for anyone).
            let camel = matches!(m.ty, mob::types_gen::id::CAMEL | mob::types_gen::id::CAMEL_HUSK);
            if !camel && (!m.tame() || !(m.passengers.is_empty() || m.passengers.contains(&player))) {
                return;
            }
            let kind = menu::MenuKind::Mount { mount: m.ty, columns: mob::gear::columns(m) as u8 };
            if !self.plugin_open(player, kind, None, Some(vehicle)) {
                return;
            }
            self.close_screen(player, false);
            let Some(p) = self.players.get_mut(&player) else { return };
            let window = p.next_window();
            p.menu = menu::Menu::mount(kind, window, vehicle);
            p.using = None;
            p.send(Event::OpenScreen { window, kind, block: None, title: None, entity: Some(vehicle) });
            self.resync(player);
            return;
        }
        let Some(chest) = mob::vehicle::chest(m) else { return };
        // A spectator does not set off the loot.
        if chest.loot_table.is_some() && spectator {
            return;
        }
        // A hopper cart shows its five slots in a hopper's screen; chests show three rows.
        let hopper = chest.items.len() == mob::vehicle::minecart::HOPPER_SLOTS;
        let at = m.pos;
        // The screen's title is the entity's display name (hover and insertion included).
        let title = self.display_name(vehicle).0;
        let kind = if hopper { menu::MenuKind::Hopper } else { menu::MenuKind::Chest(3) };
        if !self.plugin_open(player, kind, None, Some(vehicle)) {
            return;
        }
        self.unpack_vehicle_loot(vehicle, Some(player));
        self.close_screen(player, false);
        let Some(p) = self.players.get_mut(&player) else { return };
        let window = p.next_window();
        p.menu = menu::Menu::entity_storage(kind, window, vehicle);
        p.using = None;
        p.send(Event::OpenScreen { window, kind, block: None, title: Some(title), entity: Some(vehicle) });
        self.resync(player);
        // `MinecartChest.interact`, `AbstractChestBoat.interact`: a chest opening is heard
        // (and would anger piglins); a hopper cart's is not.
        if !hopper && !spectator {
            self.game_event(crate::game::gameevent::GameEvent::ContainerOpen, at, super::gameevent::GameCtx::by(player));
            self.anger_nearby_piglins(player, true);
        }
    }

    /// `unpackChestVehicleLootTable`: a vehicle chest with a loot table fills when first
    /// opened (or broken).
    pub(super) fn unpack_vehicle_loot(&mut self, vehicle: i32, by: Option<i32>) {
        let Some(m) = self.mobs.list.get_mut(&vehicle) else { return };
        let pos = m.pos;
        let Some(chest) = mob::vehicle::chest_mut(m) else { return };
        let Some(table) = chest.loot_table.take() else { return };
        let seed = std::mem::take(&mut chest.loot_seed);
        let mut items = std::mem::take(&mut chest.items);
        self.fill_loot(&mut items, &table, seed, pos, by);
        if let Some(chest) = self.mobs.list.get_mut(&vehicle).and_then(|m| mob::vehicle::chest_mut(m)) {
            chest.items = items;
            chest.version = chest.version.wrapping_add(1);
        }
    }
}
