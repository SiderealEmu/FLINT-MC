//! Item frames and paintings in the world (the entities themselves are in `mob::decor`):
//! hanging them with their items, what the simulation does for them (comparators looking
//! again, framed maps), and finding the frame in a block for a comparator.
//!
//! Frames are found by block through `Mobs::frames`, a map from block to the frames
//! hanging in it, so a comparator's look behind its block costs one lookup however many
//! frames a world has. Entries are checked when read (a frame that is gone or has moved
//! is dropped then) and a frame that finds itself under the wrong block asks to be filed
//! again on its next tick.

use super::update::{P, rel};
use super::*;
use crate::game::gameevent::GameEvent;
use crate::game::mob::decor::{self, Note};
use crate::game::mob::view::Region;
use crate::game::mob::{self, Mob, SpawnReason};
use crate::nbt::Tag;

impl Sim {
    /// The entity an item hangs on a wall, if it is one that does.
    pub(super) fn hanging_of_item(name: &str) -> Option<u16> {
        match name {
            "item_frame" => Some(mob::types_gen::id::ITEM_FRAME),
            "glow_item_frame" => Some(mob::types_gen::id::GLOW_ITEM_FRAME),
            "painting" => Some(mob::types_gen::id::PAINTING),
            _ => None,
        }
    }

    /// `HangingEntityItem.useOn`: the frame or painting goes into the block in front of the
    /// clicked face, facing out of it, if it can hang there. Paintings take the biggest
    /// picture that fits (a random one of those).
    pub(super) fn use_hanging_item(&mut self, id: i32, hand: u8, clicked: P, face: u8) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let stack = p.inv.slots[slot].clone();
        let creative = p.gamemode == 1;
        let Some(ty) = Self::hanging_of_item(stack.info().name) else { return false };
        let pos = rel(clicked, face);
        // mayPlace: paintings only on the sides of blocks, frames anywhere inside the world.
        if ty == mob::types_gen::id::PAINTING {
            if !decor::horizontal(face) {
                return false;
            }
        } else if !self.in_height(pos[1]) {
            return false;
        }
        let env = self.mob_env();
        let scene = self.mob_scene();
        let world = self.world.clone();
        let region = Region::new(&world);
        let at = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5];
        let mut m = Mob::new(ty, self.alloc_id(), at, SpawnReason::SpawnItemUse);
        decor::place(&mut m, pos, face);
        if ty == mob::types_gen::id::PAINTING {
            // Painting.create
            let mut fit: Vec<i32> = Vec::new();
            for &v in decor::placeable_variants() {
                decor::set_variant(&mut m, v);
                if decor::survives(&m, &region, &scene) {
                    fit.push(v);
                }
            }
            let area = |v: i32| {
                let (w, h) = decor::painting_size(v);
                w * h
            };
            let Some(largest) = fit.iter().map(|&v| area(v)).max() else { return false };
            fit.retain(|&v| area(v) >= largest);
            let pick = fit[m.rng.int(fit.len() as i32) as usize];
            decor::set_variant(&mut m, pick);
        }
        // EntityType.createDefaultStackConfig: the item's name, its picture, its entity data.
        if let Some(name) = stack.component("custom_name") {
            m.set_custom_name(Some(Arc::new(name.clone())));
        }
        if ty == mob::types_gen::id::PAINTING
            && let Some(v) = stack.component("painting_variant").and_then(|t| t.as_str()).and_then(decor::variant_id)
        {
            decor::set_variant(&mut m, v);
        }
        m = Self::with_item_entity_data(m, &stack);
        if !decor::survives(&m, &region, &scene) {
            return false;
        }
        let mut out = Vec::new();
        {
            let mut cx = env.cx(&region, &scene, &mut out);
            decor::play_placed(&m, &mut cx);
        }
        let at = m.pos;
        self.run_mob_actions(&env, &scene, &region, out);
        self.game_event(GameEvent::EntityPlace, at, GameCtx::by(id));
        let hung = self.add_mob(m);
        self.index_frame(hung);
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

    /// `EntityType.updateCustomEntityTag`: an item's `entity_data` component is merged
    /// into the entity it makes, as `/data merge` would.
    fn with_item_entity_data(m: Mob, stack: &ItemStack) -> Mob {
        if let Some(crate::nbt::Tag::Compound(data)) = stack.component("entity_data")
            && data.str("id").is_none_or(|n| n.strip_prefix("minecraft:").unwrap_or(n) == m.t.name)
            && data.0.iter().any(|(k, _)| k != "id")
        {
            let mut c = mob::save::save(&m);
            for (k, v) in &data.0 {
                if k != "id" {
                    c.insert(k.clone(), v.clone());
                }
            }
            if let Some(mut loaded) = mob::save::load(&c, m.id) {
                loaded.uuid = m.uuid;
                loaded.spawn_reason = m.spawn_reason;
                return loaded;
            }
        }
        m
    }

    /// A new armor stand from its item (`createDefaultStackConfig`): the item's name and
    /// entity data, turned to `yaw`.
    fn stand_from_item(&mut self, stack: &ItemStack, at: [f64; 3], yaw: f32, reason: SpawnReason) -> Mob {
        let mut m = Mob::new(mob::types_gen::id::ARMOR_STAND, self.alloc_id(), at, reason);
        if let Some(name) = stack.component("custom_name") {
            m.set_custom_name(Some(Arc::new(name.clone())));
        }
        m.yaw = yaw;
        let mut m = Self::with_item_entity_data(m, stack);
        m.head_yaw = m.yaw;
        m.body_yaw = m.yaw;
        m
    }

    /// The placing sound (`ArmorStandItem.playSound`): among the block sounds, a little
    /// low and quiet. Bedrock's is a level event.
    fn stand_placed_sound(&mut self, at: [f64; 3]) {
        let entity = mob::types::get(mob::types_gen::id::ARMOR_STAND).bedrock;
        self.decor_note(Note::BedrockEvent { pos: at, id: decor::stand::BEDROCK_PLACE, data: 0 });
        self.broadcast(Event::MobSound { java: "entity.armor_stand.place", bedrock: "", pos: at, volume: 0.75, pitch: 0.8, source: 4, entity, baby: false, block: 0 });
    }

    /// `ArmorStandItem.useOn`: the stand goes where a block would, on whatever is under
    /// that spot, facing the player in steps of 45 degrees. Nothing may be in its way,
    /// block or entity.
    pub(super) fn use_armor_stand_item(&mut self, id: i32, hand: u8, clicked: P, face: u8) -> bool {
        use super::update::DOWN;
        let Some(p) = self.players.get(&id) else { return false };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let stack = p.inv.slots[slot].clone();
        let (creative, look) = (p.gamemode == 1, p.snap.pos.yaw);
        if face == DOWN || stack.info().name != "armor_stand" {
            return false;
        }
        // BlockPlaceContext.getClickedPos
        let pos = if registry().info(self.bs(clicked)).has(flag::REPLACEABLE) { clicked } else { rel(clicked, face) };
        let t = mob::types::get(mob::types_gen::id::ARMOR_STAND);
        let feet = [pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5];
        let bb = Aabb::at(feet, t.width as f64, t.height as f64);
        let world = self.world.clone();
        let region = Region::new(&world);
        if mob::view::has_collision(&region, &bb) || self.any_entity_in(&bb) {
            return false;
        }
        // EntityType.create with `tryMoveDown` and `movedUp`: from one block up, down onto
        // whatever is within two blocks.
        let mut boxes = Vec::new();
        let search = Aabb { min: [pos[0] as f64, pos[1] as f64 - 1.0, pos[2] as f64], max: [pos[0] as f64 + 1.0, pos[1] as f64 + 1.0, pos[2] as f64 + 1.0] };
        mob::view::block_boxes(&region, &search, &mut boxes);
        let start = Aabb::at([feet[0], feet[1] + 1.0, feet[2]], t.width as f64, t.height as f64);
        let mut down = -2.0f64;
        for b in &boxes {
            if b.max[0] > start.min[0] && b.min[0] < start.max[0] && b.max[2] > start.min[2] && b.min[2] < start.max[2] && b.max[1] <= start.min[1] {
                down = down.max(b.max[1] - start.min[1]);
            }
        }
        let at = [feet[0], feet[1] + 1.0 + down, feet[2]];
        let yaw = ((mob::wrap_degrees(look - 180.0) + 22.5) / 45.0).floor() * 45.0;
        let m = self.stand_from_item(&stack, at, yaw, SpawnReason::SpawnItemUse);
        let at = m.pos;
        self.add_mob(m);
        self.stand_placed_sound(at);
        self.game_event(GameEvent::EntityPlace, at, GameCtx::by(id));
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

    /// `Level.getEntities(null, box)`: whether anything at all (but spectators) is in a box.
    fn any_entity_in(&self, bb: &Aabb) -> bool {
        self.players.values().any(|p| p.gamemode != 3 && Aabb::at([p.snap.pos.x, p.snap.pos.y, p.snap.pos.z], PLAYER_WIDTH, PLAYER_HEIGHT).intersects(bb))
            || self.mobs.list.values().any(|m| !m.removed && m.bb().intersects(bb))
            || self.entities.values().any(|e| {
                let s = e.size();
                Aabb::at(e.pos, s, s).intersects(bb)
            })
    }

    /// `PlaceArmorStandDispenseBehavior`: a stand in the block in front, facing the way the
    /// dispenser does. Nothing stops it.
    pub(super) fn dispense_armor_stand(&mut self, p: P, facing: u8, stack: &ItemStack) -> bool {
        let front = rel(p, facing);
        let at = [front[0] as f64 + 0.5, front[1] as f64, front[2] as f64 + 0.5];
        // Direction.toYRot: south 0, west 90, north 180, east 270 (up and down: 0).
        let yaw = match facing {
            super::update::NORTH => 180.0,
            super::update::WEST => 90.0,
            super::update::EAST => 270.0,
            _ => 0.0,
        };
        let m = self.stand_from_item(stack, at, yaw, SpawnReason::Dispenser);
        let at = m.pos;
        self.add_mob(m);
        self.stand_placed_sound(at);
        true
    }

    /// The armor stand part of `EquipDispenseBehavior`: a stand in the block in front that
    /// can wear the item in a free slot puts one on.
    pub(super) fn dispense_onto_stand(&mut self, front: P, stack: &mut ItemStack) -> bool {
        let bb = Aabb { min: [front[0] as f64, front[1] as f64, front[2] as f64], max: [front[0] as f64 + 1.0, front[1] as f64 + 1.0, front[2] as f64 + 1.0] };
        let Some((id, slot)) = self.mobs.list.iter().find_map(|(&id, m)| mob::decor::stand::dispenser_slot(m, stack).filter(|_| m.bb().intersects(&bb)).map(|s| (id, s))) else { return false };
        let one = stack.split(1);
        self.with_mob(id, |m, cx| mob::decor::stand::set_slot(m, cx, slot, one));
        true
    }

    /// `Cushion.isBreakingDeniedAtPosFor`: a player may not break a cushion under spawn
    /// protection or past the world border (`ServerLevel.mayInteract` at its block), however
    /// the damage reaches it (a hit, a shot, a blast they set off).
    pub(super) fn breaking_denied_at(&self, target: i32, attacker: Option<i32>) -> bool {
        let Some(a) = attacker.filter(|a| self.players.contains_key(a)) else { return false };
        let Some(m) = self.mobs.list.get(&target).filter(|m| m.ty == mob::types_gen::id::CUSHION) else { return false };
        !self.may_interact(a, m.pos.map(|v| v.floor() as i32))
    }

    /// `skipAttackInteraction` of frames, paintings, leash knots, cushions and armor stands: a
    /// player's hit takes a frame's item out or brings the thing down, and that is all of it
    /// (no sound of a blow, no wear, no hunger, no sweep). True when the attack ends there;
    /// nothing came of the hit, or it is a stand: the attack goes on.
    pub(super) fn attached_hit(&mut self, player: i32, target: i32) -> bool {
        let Some(m) = self.mobs.list.get(&target).filter(|m| !m.removed) else { return false };
        let attached = m.t.is_a(mob::types_gen::base::BLOCKATTACHEDENTITY);
        if !attached && m.ty != mob::types_gen::id::ARMOR_STAND {
            return false;
        }
        let at = decor::hang(m).map_or_else(|| m.pos.map(|v| v.floor() as i32), |h| h.pos);
        let (bb, frame) = (m.bb(), decor::is_frame(m.ty));
        // Too far away is for the attack itself to find.
        if !self.players.get(&player).is_some_and(|p| !p.dead && p.gamemode != 3 && melee::in_entity_reach(p, &bb, &self.s.combat)) {
            return false;
        }
        if !self.may_interact(player, at) {
            return true;
        }
        if !attached {
            return false;
        }
        let kind = self.players.get(&player).map_or(DamageKind::PlayerAttack, |p| p.inv.held().blow_kind(None, DamageKind::PlayerAttack));
        match self.strike_mob(player, target, None, mob::Damage::by(kind, player), 0.0, 0, |_, _, _| {}) {
            // Bedrock's frames are blocks: nobody hears a blow there.
            Some((true, ..)) if !frame => self.attached_hit_sound(player),
            Some((false, ..)) => return false,
            _ => {}
        }
        true
    }

    /// What an item frame or painting asked for while it ticked or was hit.
    pub(super) fn decor_note(&mut self, note: Note) {
        match note {
            Note::Output { pos } => self.update_neighbour_for_output_signal(pos, 0),
            Note::MapOut { map, pos, frame } => self.map_left_frame(map, pos, frame),
            Note::Index { frame } => self.index_frame(frame),
            Note::Crowded { frame, by } => {
                if by.iter().any(|o| self.mobs.list.get(o).is_some_and(|m| !m.removed)) {
                    self.with_mob(frame, |m, cx| decor::fall(m, cx));
                }
            }
            Note::Pop { pos, stack } => self.pop_resource(pos[0], pos[1], pos[2], stack),
            Note::Drop { pos, stack, invulnerable_time } => {
                let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
                let id = self.spawn_entity(pos, vel, Body::Item { stack, pickup_delay: 10 });
                if let Some(e) = self.entities.get_mut(&id) {
                    e.invulnerable_time = invulnerable_time;
                }
            }
            Note::CartShove { cart, stand } => {
                // `AbstractMinecart.push(stand)`: the cart rolls away, the stand gets a
                // quarter of the push back.
                let Some(pos) = self.mobs.list.get(&stand).filter(|m| !m.removed).map(|m| m.pos) else { return };
                let back = self.mobs.list.get_mut(&cart).filter(|c| !c.removed && !c.no_physics && !c.passengers.contains(&stand)).and_then(|c| mob::vehicle::minecart::pushed_by(c, pos));
                if let Some(b) = back
                    && let Some(m) = self.mobs.list.get_mut(&stand)
                {
                    m.vel = [m.vel[0] + b[0], m.vel[1], m.vel[2] + b[1]];
                }
            }
            Note::Splinters { pos, spread, block, bedrock } => {
                // `sendParticles(BLOCK <block>, ..., 10, spread, 0.05)`.
                let mut options = crate::nbt::Compound::new();
                options.insert("block_state", Tag::String(block.into()));
                if let Some(particle) = crate::game::particle::by_name("minecraft:block").and_then(|ty| crate::game::particle::parse(ty, Some(&options)).ok()) {
                    let ev = crate::game::command_out::CmdEvent::Particle { particle, force: false, pos, delta: spread, speed: 0.05, count: 10 };
                    self.broadcast_near(pos, 32.0, Event::Cmd(std::sync::Arc::new(ev)));
                }
                // Bedrock has no such particle: BDS bursts the block there instead (level
                // event 2021, block break particles without the sound).
                if let Some(at) = bedrock {
                    let state = crate::data::blocks::registry().block(block).map_or(0, |b| b.default);
                    let data = crate::data::java_to_bedrock()[state as usize] as i32;
                    self.broadcast_near(at, 32.0, Event::BedrockLevelEvent { pos: [at[0] as f32, at[1] as f32, at[2] as f32], id: 2021, data });
                }
            }
            Note::BedrockEvent { pos, id, data } => self.broadcast_near(pos, 64.0, Event::BedrockLevelEvent { pos: pos.map(|v| v as f32), id, data }),
            Note::BedrockSound { pos, name, extra } => self.broadcast_near(pos, 64.0, Event::LevelSound { pos, name, extra, state: 0, entity: "" }),
            Note::BedrockActorSound { id, pos, name } => {
                if let Some(entity) = self.mobs.list.get(&id).map(|m| m.t.bedrock) {
                    self.broadcast_near(pos, 64.0, Event::ActorSound { id, pos, name, entity });
                }
            }
            Note::Sound { cushion, pos, java } => self.cushion_sound_at(cushion, pos, java, 1.0, 1.0, 6),
            Note::Sit { cushion, player } => {
                // `Cushion.interact`: `player.startRiding(this)`, heard when it worked.
                if self.start_riding(player, cushion, false) {
                    self.cushion_sound(cushion, "entity.cushion.sit");
                }
            }
        }
    }

    /// A cushion's own sound (`Entity.playSound`: neutral, at full volume), unless it is
    /// silent.
    pub(super) fn cushion_sound(&mut self, cushion: i32, java: &'static str) {
        let Some(m) = self.mobs.list.get(&cushion).filter(|m| !m.silent) else { return };
        let pos = m.pos;
        self.cushion_sound_at(cushion, pos, java, 1.0, 1.0, 6);
    }

    /// A cushion sound at `pos`. Bedrock players get BDS's sound instead, tied to the
    /// cushion's actor (the break at its middle; nothing when someone gets up).
    pub(super) fn cushion_sound_at(&mut self, cushion: i32, pos: [f64; 3], java: &'static str, volume: f32, pitch: f32, source: u8) {
        self.broadcast(Event::MobSound { java, bedrock: "", pos, volume, pitch, source, entity: "", baby: false, block: 0 });
        let name = decor::cushion::bedrock_sound(java);
        if !name.is_empty() {
            let at = if java == "entity.cushion.break" { [pos[0], pos[1] + decor::cushion::BEDROCK_HEIGHT / 2.0, pos[2]] } else { pos };
            self.broadcast(Event::ActorSound { id: cushion, pos: at, name, entity: mob::types::get(mob::types_gen::id::CUSHION).bedrock });
        }
    }

    /// `Cushion.removePassenger`: someone got up from a cushion that is still there (and
    /// `HappyGhast.removePassenger`).
    pub(super) fn passenger_left(&mut self, vehicle: i32) {
        self.ghast_riders(vehicle, false);
        if self.mobs.list.get(&vehicle).is_some_and(|v| v.ty == mob::types_gen::id::CUSHION && !v.removed && !v.dead) {
            self.cushion_sound(vehicle, "entity.cushion.get_up");
        }
    }

    /// `CushionItem.useOn`: a cushion on top of the clicked block, at the height of the
    /// click (for cauldrons, hoppers and composters, of where the click meets their
    /// collision inside), facing the way the player looks in steps of 90 degrees.
    pub(super) fn use_cushion_item(&mut self, id: i32, hand: u8, clicked: P, face: u8, cursor: [f32; 3]) -> bool {
        use super::update::UP;
        let Some(p) = self.players.get(&id) else { return false };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let stack = p.inv.slots[slot].clone();
        let Some(color) = decor::cushion::color_of_item(&stack) else { return false };
        let (creative, look, eye) = (p.gamemode == 1, p.snap.pos.yaw, p.eye());
        let world = self.world.clone();
        let region = Region::new(&world);
        let mut at = [clicked[0] as f64 + cursor[0] as f64, clicked[1] as f64 + cursor[1] as f64, clicked[2] as f64 + cursor[2] as f64];
        let mut face = face;
        let state = self.bs(clicked);
        if crate::data::items::tags().block("cushion_uses_collision_shape").is_some_and(|t| t.contains(registry().block_index(state))) {
            // recalculateContextForSpecialCollisionShapes: on along the same line, a
            // thousandth of a block past the outline, against the collision shape.
            let d = [at[0] - eye[0], at[1] - eye[1], at[2] - eye[2]];
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            if len > 0.0 {
                let to = [at[0] + d[0] / len * 0.001, at[1] + d[1] / len * 0.001, at[2] + d[2] / len * 0.001];
                if let Some((point, f)) = decor::cushion::clip_collision(state, clicked, eye, to) {
                    at = point;
                    face = f;
                }
            }
        }
        if face != UP {
            return false;
        }
        // BlockPlaceContext.getClickedPos
        let pos = if registry().info(state).has(flag::REPLACEABLE) { clicked } else { rel(clicked, face) };
        let spot = [pos[0] as f64 + 0.5, at[1], pos[2] as f64 + 0.5];
        let bb = decor::cushion::box_at(spot);
        if !decor::cushion::can_be_placed_at(&region, &bb) {
            return false;
        }
        if self.mobs.list.values().any(|m| !m.removed && m.ty == mob::types_gen::id::CUSHION && m.bb().intersects(&bb)) {
            return false;
        }
        let mut m = Mob::new(mob::types_gen::id::CUSHION, self.alloc_id(), spot, SpawnReason::SpawnItemUse);
        if let Some(name) = stack.component("custom_name") {
            m.set_custom_name(Some(Arc::new(name.clone())));
        }
        let mut m = Self::with_item_entity_data(m, &stack);
        decor::cushion::set_color(&mut m, color);
        // snapTo(spot, Direction.fromYRot(yaw).toYRot(), 0)
        let yaw = ((look / 90.0 + 0.5).floor() as i32 & 3) as f32 * 90.0;
        m.pos = spot;
        m.old_pos = spot;
        (m.yaw, m.pitch, m.old_yaw, m.head_yaw, m.body_yaw) = (yaw, 0.0, yaw, yaw, yaw);
        if let Some(h) = decor::hang_mut(&mut m) {
            h.pos = [spot[0].floor() as i32, spot[1].floor() as i32, spot[2].floor() as i32];
        }
        let silent = m.silent;
        let cushion = self.add_mob(m);
        self.with_mob(cushion, |m, cx| decor::cushion::destroy_if_in_fire(m, cx));
        if !silent {
            self.cushion_sound_at(cushion, spot, "entity.cushion.place", 0.75, 0.8, 4);
        }
        self.game_event(GameEvent::EntityPlace, spot, GameCtx::by(id));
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

    /// File an item frame under the block it hangs in.
    pub(super) fn index_frame(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get_mut(&id) else { return };
        if m.removed || !decor::is_frame(m.ty) {
            return;
        }
        let Some(h) = decor::hang_mut(m) else { return };
        let (old, pos) = (h.indexed, h.pos);
        if old == Some(pos) {
            return;
        }
        h.indexed = Some(pos);
        if let Some(old) = old
            && let Some(list) = self.mobs.frames.get_mut(&old)
        {
            list.retain(|&f| f != id);
            if list.is_empty() {
                self.mobs.frames.remove(&old);
            }
        }
        let list = self.mobs.frames.entry(pos).or_default();
        if !list.contains(&id) {
            list.push(id);
        }
    }

    /// The item frames hanging in a block (ids in the order they were filed). Entries for
    /// frames that are gone or hang elsewhere now are dropped on the way.
    pub(super) fn frames_at(&mut self, pos: P) -> Vec<i32> {
        let Some(list) = self.mobs.frames.get(&pos) else { return Vec::new() };
        let live: Vec<i32> =
            list.iter().copied().filter(|id| self.mobs.list.get(id).is_some_and(|m| !m.removed && decor::hang(m).is_some_and(|h| h.pos == pos))).collect();
        if live.len() != list.len() {
            if live.is_empty() {
                self.mobs.frames.remove(&pos);
            } else {
                self.mobs.frames.insert(pos, live.clone());
            }
        }
        live
    }

    /// `ComparatorBlock.getItemFrame` and the frame's `getAnalogOutput`: what the one item
    /// frame hanging in a block and facing `dir` gives a comparator (nothing when there is
    /// no such frame, or more than one).
    pub(super) fn item_frame_signal(&mut self, pos: P, dir: u8) -> Option<i32> {
        if self.mobs.frames.is_empty() {
            return None;
        }
        let mut found = None;
        for id in self.frames_at(pos) {
            let m = &self.mobs.list[&id];
            if decor::direction(m) == dir {
                if found.is_some() {
                    return None;
                }
                found = Some(decor::analog_output(m));
            }
        }
        found
    }

    /// Something moved or pushed an entity that hangs on a wall (a piston, the shove of an
    /// explosion): it comes off. False for every other entity.
    pub(super) fn knock_off_hanging(&mut self, id: i32) -> bool {
        if !self.mobs.list.get(&id).is_some_and(|m| m.t.is_a(mob::types_gen::base::BLOCKATTACHEDENTITY)) {
            return false;
        }
        self.with_mob(id, |m, cx| decor::knocked_off(m, cx));
        true
    }

    /// `Entity.isInWater` for any entity (an explosion's source in water spares what hangs
    /// on walls).
    pub(super) fn entity_in_water(&self, id: i32) -> bool {
        if let Some(m) = self.mobs.list.get(&id) {
            return m.in_water();
        }
        self.entities.get(&id).is_some_and(|e| {
            let s = e.size();
            projectile::touching_fluid(&self.world, &Aabb::at(e.pos, s, s), true)
        })
    }

    /// `MapItemSavedData.removedFromFrame`: the map forgets the frame's marker.
    fn map_left_frame(&mut self, map: i32, pos: P, frame: i32) {
        if let Some(data) = self.maps.get(map) {
            data.removed_from_frame(pos, frame);
        }
    }

    /// `ServerEntity.sendChanges` for item frames holding maps, every tenth tick: every
    /// player of the level is kept up to date on the map (vanilla sends framed maps to all
    /// of a dimension's players, however far away, so a wall of maps is whole the moment
    /// it comes into view), and the frame gets its marker on the map.
    ///
    /// This reaches every player from every loaded frame: see the far-reach list in
    /// docs/multicore-ticking.md. Frames without maps cost one look each.
    pub(super) fn tick_framed_maps(&mut self) {
        if self.mobs.frames.is_empty() || self.players.is_empty() {
            return;
        }
        // (frame, map, block, facing in degrees, the map item's own markers)
        let mut held: Vec<(i32, i32, P, i32, Option<Tag>)> = Vec::new();
        for ids in self.mobs.frames.values() {
            for id in ids {
                let Some(m) = self.mobs.list.get(id).filter(|m| !m.removed) else { continue };
                let stack = decor::item(m);
                if stack.is_empty() || stack.info().name != "filled_map" {
                    continue;
                }
                let (Some(map), Some(h)) = (decor::framed_map(stack), decor::hang(m)) else { continue };
                held.push((*id, map, h.pos, decor::dir_2d(decor::direction(m)) * 90, stack.component("map_decorations").cloned()));
            }
        }
        if held.is_empty() {
            return;
        }
        held.sort_unstable_by_key(|h| h.0);
        let mut pids: Vec<i32> = self.players.keys().copied().collect();
        pids.sort_unstable();
        let tick = self.tick;
        for (frame, mid, pos, rotation, statics) in held {
            for &pid in &pids {
                let Some(p) = self.players.get(&pid) else { continue };
                let Some(data) = self.maps.get(mid) else { break };
                // `tickCarriedBy(player, stack, frame)`.
                let name = p.snap.name.clone();
                data.holder(pid, &name);
                if !maps::carries(p, mid) {
                    data.remove_decoration(&name);
                }
                let holders: Vec<i32> = data.holders.iter().map(|h| h.player).collect();
                for other in holders {
                    match self.players.get(&other) {
                        Some(o) if other != pid && maps::hidden_from_maps(o) => data.remove_decoration(&o.snap.name),
                        Some(_) => {}
                        None => data.drop_holder(other),
                    }
                }
                if data.tracking {
                    data.frame_marker(pos, rotation, frame, tick);
                }
                if let Some(Tag::Compound(fixed)) = &statics {
                    for (key, d) in &fixed.0 {
                        let Some(d) = d.as_compound() else { continue };
                        if data.has_decoration(key) {
                            continue;
                        }
                        let Some(ty) = d.str("type").and_then(crate::game::map::decoration_id) else { continue };
                        let (x, z, rot) = (d.float("x").unwrap_or(0.0), d.float("z").unwrap_or(0.0), d.float("rotation").unwrap_or(0.0));
                        data.add_decoration(ty, key, x, z, rot, None, Some(tick));
                    }
                }
                if let Some(u) = data.next_update(mid, pid) {
                    p.send(Event::MapData(Arc::new(u)));
                }
            }
        }
    }

    /// `ItemFrame.interact`: a filled map whose markers are past the limit (256 banners
    /// and frames) does not go into another frame.
    pub(super) fn frame_refuses_map(&mut self, target: i32, held: &ItemStack) -> bool {
        if held.is_empty() || held.info().name != "filled_map" {
            return false;
        }
        let empty_frame =
            self.mobs.list.get(&target).is_some_and(|m| decor::is_frame(m.ty) && decor::item(m).is_empty() && decor::hang(m).is_some_and(|h| !h.fixed));
        if !empty_frame {
            return false;
        }
        decor::framed_map(held).and_then(|map| self.maps.get(map)).is_some_and(|data| data.tracked_over(256))
    }
}
