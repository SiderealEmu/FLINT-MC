//! Items, experience orbs, falling blocks and lit TNT in vanilla's saved form
//! (`Entity.saveWithoutId`/`load` and each type's additional save data): what `/data` shows
//! and `/summon` takes, and how the entity files keep them with their chunks.

use super::*;
use crate::game::mob::save::{read_motion, read_pos, read_seen_by, read_tags, read_unsaved, save_seen_by, save_unsaved, uuid_of, uuid_tag};
use crate::nbt::{Compound, Tag};

/// The age of an item that never despawns (`ItemEntity.setUnlimitedLifetime`).
pub(super) const UNLIMITED_AGE: i32 = -32768;

/// What only few of them have, kept in a box of its own so the rest stay small.
#[derive(Clone, Default, Debug)]
pub(super) struct More {
    /// Scoreboard tags (`/tag`).
    pub tags: super::tagged::Tags,
    /// The name, whether it always shows, the glowing outline and `Silent`, as clients are
    /// told them.
    pub look: EntityLook,
    pub frozen: i32,
    /// Air that is gone (`Air` is 300 less this): only data says so for what never breathes.
    pub airless: i32,
    /// `data`: custom data.
    pub data: Option<Compound>,
    /// `ItemEntity.target`: the only player who may pick it up (`/give` to a full inventory).
    pub owner: Option<Uuid>,
    /// `ItemEntity.thrower`: who threw it.
    pub thrower: Option<Uuid>,
    /// The only players who are shown it (`Mob::seen_by`).
    pub seen_by: Option<Arc<[Uuid]>>,
    /// It is not kept with its chunk (`Mob::unsaved`).
    pub unsaved: bool,
    /// `PrimedTnt.owner` as saved, until that entity is in the world.
    pub lit_by: Option<Uuid>,
    /// `FallingBlockEntity.blockData`: what the block entity gets where it lands.
    pub tile: Option<Compound>,
    /// `FallHurtAmount` and `FallHurtMax` of a falling block that hurts nobody.
    pub harmless: Option<(f32, i32)>,
}

/// The entity type a saved form names, if it is one of these four.
pub(super) fn kind_of(c: &Compound) -> Option<&str> {
    let id = c.str("id")?;
    let id = id.strip_prefix("minecraft:").unwrap_or(id);
    matches!(id, "item" | "experience_orb" | "falling_block" | "tnt").then_some(id)
}

fn default_state(block: &str) -> u16 {
    registry().block(block).map_or(0, |b| b.default)
}

fn flag(on: bool) -> Tag {
    Tag::Byte(on as i8)
}

fn uuid_in(c: &Compound, k: &str) -> Option<Uuid> {
    c.get(k).and_then(uuid_of)
}

/// 26.x `BlockState.CODEC`: a block name, or `{id, properties}` (the older `Name` and
/// `Properties` are not read; an entity then falls back to its default block).
fn block_state_codec(t: &Tag) -> Option<u16> {
    let r = registry();
    match t {
        Tag::String(name) => r.block(name).map(|b| b.default),
        Tag::Compound(c) => {
            let name = c.str("id")?;
            let props = c.compound("properties");
            r.state(name, |k| props.and_then(|p| p.str(k)))
        }
        _ => None,
    }
}

impl Body {
    /// A new one of a type, as its constructor leaves it.
    pub(super) fn new(kind: &str) -> Body {
        match kind {
            "item" => Body::Item { stack: ItemStack::EMPTY, pickup_delay: 0 },
            "experience_orb" => Body::Xp { value: 0, count: 1 },
            // `new PrimedTnt(type, level)`: 80 ticks of fuse and no hop.
            "tnt" => Body::Tnt(Box::new(explosion::Tnt { fuse: 80, power: 4.0, owner: None, state: default_state("tnt"), used_portal: false })),
            _ => Body::Falling(Box::new(falling::Falling {
                state: default_state("sand"),
                time: 0,
                drop_item: true,
                cancel_drop: false,
                hurt: None,
            })),
        }
    }
}

impl Entity {
    pub(super) fn more_mut(&mut self) -> &mut More {
        self.more.get_or_insert_default()
    }

    /// The entity type's id.
    pub(super) fn type_id(&self) -> &'static str {
        match self.body {
            Body::Item { .. } => "minecraft:item",
            Body::Xp { .. } => "minecraft:experience_orb",
            Body::Falling(_) => "minecraft:falling_block",
            Body::Tnt(_) => "minecraft:tnt",
        }
    }

    /// `ItemEntity.target`.
    pub(super) fn owner(&self) -> Option<Uuid> {
        self.more.as_ref().and_then(|m| m.owner)
    }

    /// The only players who are shown it, if a plugin said so.
    pub(super) fn seen_by(&self) -> Option<&Arc<[Uuid]>> {
        self.more.as_ref()?.seen_by.as_ref()
    }

    /// Whether a plugin made it for as long as it is in play.
    pub(super) fn unsaved(&self) -> bool {
        self.more.as_ref().is_some_and(|m| m.unsaved)
    }

    /// `Entity.saveWithoutId` and the type's `addAdditionalSaveData`, with the `id`.
    /// `lit_by`: the UUID of who lit the TNT.
    fn save(&self, lit_by: Option<Uuid>) -> Compound {
        let mut c = Compound::new();
        c.insert("id", Tag::String(self.type_id().into()));
        c.insert("Pos", Tag::List(6, self.pos.iter().map(|&v| Tag::Double(v)).collect()));
        c.insert("Motion", Tag::List(6, self.vel.iter().map(|&v| Tag::Double(v)).collect()));
        c.insert("Rotation", Tag::List(5, vec![Tag::Float(self.rot[0]), Tag::Float(self.rot[1])]));
        c.insert("fall_distance", Tag::Double(self.fall));
        c.insert("Fire", Tag::Short(self.fire as i16));
        c.insert("Air", Tag::Short((300 - self.more.as_ref().map_or(0, |m| m.airless)) as i16));
        c.insert("OnGround", flag(self.on_ground));
        c.insert("Invulnerable", flag(self.invulnerable));
        c.insert("PortalCooldown", Tag::Int(self.portal.cooldown));
        if self.invulnerable_time > 0 {
            c.insert("invulnerable_time", Tag::Int(self.invulnerable_time));
        }
        c.insert("UUID", uuid_tag(self.uuid));
        if self.no_gravity {
            c.insert("NoGravity", flag(true));
        }
        if self.visual_fire {
            c.insert("HasVisualFire", flag(true));
        }
        let more = self.more.as_deref();
        if let Some(m) = more {
            if let Some(n) = &m.look.name {
                c.insert("CustomName", (**n).clone());
            }
            for (k, v) in [("CustomNameVisible", m.look.name_visible), ("Silent", m.look.silent), ("Glowing", m.look.glowing)] {
                if v {
                    c.insert(k, flag(true));
                }
            }
            if m.frozen > 0 {
                c.insert("TicksFrozen", Tag::Int(m.frozen));
            }
            if !m.tags.is_empty() {
                let mut tags = m.tags.to_vec();
                crate::nbt::java_set_order(&mut tags);
                c.insert("Tags", Tag::List(8, tags.into_iter().map(Tag::String).collect()));
            }
            if let Some(d) = &m.data {
                c.insert("data", Tag::Compound(d.clone()));
            }
            save_seen_by(&mut c, m.seen_by.as_deref());
            save_unsaved(&mut c, m.unsaved);
        }
        match &self.body {
            Body::Item { stack, pickup_delay } => {
                c.insert("Health", Tag::Short(self.health));
                c.insert("Age", Tag::Short(self.age as i16));
                c.insert("PickupDelay", Tag::Short(*pickup_delay));
                for (k, u) in [("Thrower", more.and_then(|m| m.thrower)), ("Owner", self.owner())] {
                    if let Some(u) = u {
                        c.insert(k, uuid_tag(u));
                    }
                }
                c.insert("Item", Tag::Compound(stack.to_nbt()));
            }
            Body::Xp { value, count } => {
                c.insert("Health", Tag::Short(self.health));
                c.insert("Age", Tag::Short(self.age as i16));
                c.insert("Value", Tag::Short(*value as i16));
                c.insert("Count", Tag::Int(*count as i32));
            }
            Body::Tnt(t) => {
                c.insert("fuse", Tag::Short(t.fuse as i16));
                c.insert("block_state", crate::world::chunk::state_tag(t.state));
                if t.power != 4.0 {
                    c.insert("explosion_power", Tag::Float(t.power));
                }
                if let Some(u) = lit_by {
                    c.insert("owner", uuid_tag(u));
                }
            }
            Body::Falling(f) => {
                c.insert("BlockState", crate::world::chunk::state_tag(f.state));
                c.insert("Time", Tag::Int(f.time));
                c.insert("DropItem", flag(f.drop_item));
                c.insert("HurtEntities", flag(f.hurt.is_some()));
                let (amount, max) = f.hurt.or(more.and_then(|m| m.harmless)).unwrap_or((0.0, 40));
                c.insert("FallHurtAmount", Tag::Float(amount));
                c.insert("FallHurtMax", Tag::Int(max));
                if let Some(t) = more.and_then(|m| m.tile.as_ref()) {
                    c.insert("TileEntityData", Tag::Compound(t.clone()));
                }
                c.insert("CancelDrop", flag(f.cancel_drop));
            }
        }
        c
    }

    /// `Entity.load` and the type's `readAdditionalSaveData`: what the data leaves out goes
    /// back to its default. The UUID is the caller's to read, and so is a position left out.
    /// False for an item with nothing in it, which discards itself.
    fn read(&mut self, c: &Compound) -> bool {
        if c.get("Pos").is_some() {
            self.pos = read_pos(c).unwrap_or_default();
        }
        self.vel = read_motion(c);
        let [yaw, pitch] = c.numbers::<2>("Rotation").unwrap_or_default().map(|v| if (v as f32).is_finite() { v as f32 % 360.0 } else { 0.0 });
        self.rot = [yaw, pitch.clamp(-90.0, 90.0)];
        self.fire = c.short("Fire").unwrap_or(0) as i32;
        self.on_ground = c.flag("OnGround");
        self.fall = c.float("fall_distance").unwrap_or(0.0);
        self.invulnerable = c.flag("Invulnerable");
        self.invulnerable_time = c.int("invulnerable_time").unwrap_or(0) as i32;
        self.portal.cooldown = c.int("PortalCooldown").unwrap_or(0) as i32;
        self.no_gravity = c.flag("NoGravity");
        self.visual_fire = c.flag("HasVisualFire");
        let look = EntityLook {
            name: c.get("CustomName").map(|n| Arc::new(n.clone())),
            name_visible: c.flag("CustomNameVisible"),
            silent: c.flag("Silent"),
            glowing: c.flag("Glowing"),
        };
        let mut more = More {
            tags: read_tags(c).into(),
            look,
            frozen: c.int("TicksFrozen").unwrap_or(0) as i32,
            airless: 300 - c.int("Air").unwrap_or(300) as i32,
            data: c.compound("data").filter(|d| !d.0.is_empty()).cloned(),
            seen_by: read_seen_by(c),
            unsaved: read_unsaved(c),
            ..More::default()
        };
        let short = |k: &str, d: i16| c.short(k).unwrap_or(d);
        let mut there = true;
        match &mut self.body {
            Body::Item { stack, pickup_delay } => {
                self.health = short("Health", 5);
                self.age = short("Age", 0) as i32;
                *pickup_delay = short("PickupDelay", 0);
                more.owner = uuid_in(c, "Owner");
                more.thrower = uuid_in(c, "Thrower");
                *stack = c.compound("Item").map(ItemStack::from_nbt).unwrap_or_default();
                there = !stack.is_empty();
            }
            Body::Xp { value, count } => {
                self.health = short("Health", 5);
                self.age = short("Age", 0) as i32;
                *value = short("Value", 0).max(0) as u16;
                *count = c.int("Count").filter(|&n| n > 0).unwrap_or(1).min(u16::MAX as i64) as u16;
            }
            Body::Tnt(t) => {
                t.fuse = short("fuse", 80) as i32;
                t.state = c.get("block_state").and_then(block_state_codec).unwrap_or_else(|| default_state("tnt"));
                t.power = c.float("explosion_power").map_or(4.0, |p| (p as f32).clamp(0.0, 128.0));
                t.owner = None;
                more.lit_by = uuid_in(c, "owner");
            }
            Body::Falling(f) => {
                f.state = c.get("BlockState").and_then(block_state_codec).unwrap_or_else(|| default_state("sand"));
                f.time = c.int("Time").unwrap_or(0) as i32;
                let anvil = falling::fallable(f.state) == Some(falling::Fb::Anvil);
                let hurts = c.bool("HurtEntities").unwrap_or(anvil);
                let harm = (c.float("FallHurtAmount").unwrap_or(0.0) as f32, c.int("FallHurtMax").unwrap_or(40) as i32);
                f.hurt = hurts.then_some(harm);
                more.harmless = (!hurts && harm != (0.0, 40)).then_some(harm);
                f.drop_item = c.bool("DropItem").unwrap_or(true);
                f.cancel_drop = c.flag("CancelDrop");
                more.tile = c.compound("TileEntityData").cloned();
            }
        }
        self.more = (!more.is_plain()).then(|| Box::new(more));
        there
    }
}

impl More {
    /// Nothing in it.
    fn is_plain(&self) -> bool {
        self.tags.is_empty()
            && self.look == EntityLook::default()
            && self.frozen == 0
            && self.airless == 0
            && self.data.is_none()
            && self.owner.is_none()
            && self.thrower.is_none()
            && self.lit_by.is_none()
            && self.tile.is_none()
            && self.harmless.is_none()
    }
}

impl Sim {
    /// The saved form of an item, orb, falling block or lit TNT, with what rides it under
    /// `Passengers`.
    pub(super) fn simple_nbt(&self, id: i32) -> Option<Compound> {
        if self.entities.contains_key(&id) { self.save_with_passengers(id) } else { None }
    }

    /// Whether an entity is not kept with its chunk.
    pub(super) fn unsaved(&self, id: i32) -> bool {
        self.mobs.list.get(&id).map_or_else(|| self.entities.get(&id).is_some_and(Entity::unsaved), |m| m.unsaved)
    }

    /// The same without its riders.
    pub(super) fn light_nbt(&self, id: i32) -> Option<Compound> {
        let e = self.entities.get(&id)?;
        let lit_by = match &e.body {
            Body::Tnt(t) => t.owner.and_then(|o| self.ent(o)).map(|o| o.uuid).or_else(|| e.more.as_ref().and_then(|m| m.lit_by)),
            _ => None,
        };
        Some(e.save(lit_by))
    }

    /// `Entity.load` on an item, orb, falling block or lit TNT already here (`/data merge`,
    /// `/summon`): it keeps its UUID, and its position if the data has none.
    pub(super) fn load_entity_nbt(&mut self, id: i32, c: &Compound) {
        let Some(e) = self.entities.get_mut(&id) else { return };
        let looked = e.more.as_ref().is_some_and(|m| m.look != EntityLook::default());
        let there = e.read(c);
        (e.sent_pos, e.sent_vel) = (e.pos, e.vel);
        let (pos, vel) = (e.pos, e.vel);
        let mut snap = e.snapshot(id);
        if looked && snap.look.is_none() {
            // Clients still show the old name and outline: take them off.
            snap.look = Some(Default::default());
        }
        self.item_index.0 = u64::MAX;
        if !there {
            self.entities.remove(&id);
            self.broadcast(Event::EntitiesRemoved(vec![id]));
            return;
        }
        self.broadcast(Event::EntityChanged(snap));
        self.broadcast(Event::EntitiesMoved(vec![(id, pos, vel)]));
    }

    /// An item, orb, falling block or lit TNT out of its chunk's entity file. `None` for
    /// other types, data that makes no entity, and a UUID already in the world (vanilla's
    /// entity manager refuses those).
    /// `at`: where it goes whatever the data says (`/summon`, spawners).
    pub(super) fn load_simple(&mut self, c: &Compound, at: Option<[f64; 3]>) -> Option<i32> {
        let mut e = Entity::new(Body::new(kind_of(c)?));
        if let Some(u) = uuid_in(c, "UUID") {
            e.uuid = u;
        }
        if at.is_none() && c.get("Pos").is_none() {
            return None;
        }
        if !e.read(c) {
            self.load_alone(c, at);
            return None;
        }
        if self.entities.by_uuid(e.uuid).is_some() || self.mobs.list.by_uuid(e.uuid).is_some() {
            return None;
        }
        e.pos = at.unwrap_or(e.pos);
        (e.sent_pos, e.sent_vel) = (e.pos, e.vel);
        let id = self.alloc_id();
        self.entities.insert(id, e);
        self.item_index.0 = u64::MAX;
        Some(id)
    }

    /// An item with nothing in it is gone at once, but what rides it comes (`addFreshEntity` for
    /// each of them).
    fn load_alone(&mut self, c: &Compound, at: Option<[f64; 3]>) {
        for rider in c.list("Passengers").unwrap_or_default().iter().filter_map(Tag::as_compound) {
            let at = at.or_else(|| if rider.get("Pos").is_none() { read_pos(c) } else { None });
            match at {
                Some(at) => _ = self.summon_with_riders(rider, at),
                None => _ = self.load_with_passengers(rider),
            }
        }
    }

    /// `/summon` of one of these four with its data, at `pos` whatever the data says. `None`
    /// for an item with nothing in it, which is gone before it is there.
    pub(super) fn summon_simple(&mut self, kind: &str, pos: [f64; 3], c: &Compound) -> Option<i32> {
        let mut e = Entity::new(Body::new(kind));
        let uuid = uuid_in(c, "UUID");
        if !e.read(c) {
            self.load_alone(c, Some(pos));
            return None;
        }
        e.uuid = uuid.unwrap_or(e.uuid);
        (e.pos, e.sent_pos, e.sent_vel) = (pos, pos, e.vel);
        let id = self.add_entity(e);
        self.summon_riders(id, c, pos);
        Some(id)
    }

    /// Take saved ones out of the world, and what rides them: players stop seeing them. (One
    /// that rides goes when its mount does.)
    pub(super) fn put_simple_away(&mut self, ids: &[i32], out: &mut Vec<Compound>) {
        let mut gone = Vec::new();
        for &id in ids {
            if self.mobs.stacked.contains(&id) {
                if self.saves_as_root(id)
                    && let Some(c) = self.simple_nbt(id)
                {
                    if !self.unsaved(id) {
                        out.push(c);
                    }
                    self.remove_with_passengers(id);
                }
            } else if let Some(c) = self.simple_nbt(id) {
                if !self.unsaved(id) {
                    out.push(c);
                }
                self.entities.remove(&id);
                gone.push(id);
            }
        }
        if !gone.is_empty() {
            self.item_index.0 = u64::MAX;
            self.broadcast(Event::EntitiesRemoved(gone));
        }
    }

    /// Who lit a TNT, for its blast (`PrimedTnt.getOwner`): the saved UUID is looked up
    /// when the entity is not known by id.
    pub(super) fn tnt_owner(&self, id: i32) -> Option<i32> {
        let e = self.entities.get(&id)?;
        let Body::Tnt(t) = &e.body else { return None };
        t.owner.or_else(|| e.more.as_ref().and_then(|m| m.lit_by).and_then(|u| self.ent_by_uuid(u)))
    }

    /// The items, orbs, falling blocks and lit TNT that tick now, in id order: those in
    /// chunks within simulation distance of a player, kept going by a ticket, or on the End's
    /// arena during the dragon fight. Elsewhere time stands still for them, so nothing
    /// despawns or falls in a chunk nobody is near.
    pub(super) fn ticking_entities(&self) -> Vec<i32> {
        let dist = self.s.simulation_distance;
        let near = self.kept_going();
        let forced = &*self.cmd.forced;
        let arena = if self.arena_active() { dragon_fight::ARENA_RADIUS - 2 } else { -1 };
        let ticks = |(cx, cz): (i32, i32)| {
            (self.eng.tick_all
                || near.iter().any(|&(px, pz)| (cx - px).abs() <= dist && (cz - pz).abs() <= dist)
                || forced.entities_tick((cx, cz))
                || (cx.abs() <= arena && cz.abs() <= arena))
                && self.world.is_loaded(ChunkPos { x: cx, z: cz })
                && self.surrounded(ChunkPos { x: cx, z: cz })
        };
        // Many share a chunk: ask once for each.
        let mut asked: HashMap<(i32, i32), bool> = HashMap::new();
        let mut ids: Vec<i32> = self.entities.iter().filter(|(_, e)| *asked.entry(e.chunk()).or_insert_with_key(|&c| ticks(c))).map(|(&id, _)| id).collect();
        ids.sort_unstable();
        ids
    }
}

impl Entity {
    pub(super) fn chunk(&self) -> (i32, i32) {
        ((self.pos[0].floor() as i32) >> 4, (self.pos[2].floor() as i32) >> 4)
    }
}
