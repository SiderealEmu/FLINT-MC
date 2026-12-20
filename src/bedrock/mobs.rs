//! Bedrock Edition packets for mobs: AddActor, actor metadata translated from the Java data
//! values the server keeps (Geyser's entity translators are the reference), movement,
//! attributes, equipment, actor events and mob sounds.

use super::item;
use super::packets::*;
use crate::game::ItemStack;
use crate::game::mob::data::{Synced, Value, flag, mob_flag};
use crate::game::mob::track::{MobSpawn, MobUpdate};
use crate::game::mob::types_gen::{base, id as ty, meta as m};
use crate::game::mob::{slot, types};
use crate::net::buf::Put;

/// Bedrock metadata keys used here.
mod key {
    pub const FLAGS: u32 = 0;
    pub const VARIANT: u32 = 2;
    pub const COLOR: u32 = 3;
    pub const NAME: u32 = 4;
    pub const AIR: u32 = 7;
    pub const SCALE: u32 = 38;
    pub const MAX_AIR: u32 = 42;
    pub const WIDTH: u32 = 53;
    pub const HEIGHT: u32 = 54;
    /// Where a rider sits on what it rides (vec3), and whether it keeps its rotation.
    pub const SEAT_OFFSET: u32 = 56;
    pub const SEAT_LOCK_RIDER_ROTATION: u32 = 57;
    pub const ALWAYS_SHOW_NAME: u32 = 81;
    pub const FLAGS_TWO: u32 = 92;
}

/// Bedrock actor flags (bit numbers; 64 and up go in `FLAGS_TWO`).
mod bf {
    pub const ON_FIRE: u32 = 0;
    pub const SNEAKING: u32 = 1;
    pub const SPRINTING: u32 = 3;
    pub const INVISIBLE: u32 = 5;
    pub const BABY: u32 = 11;
    pub const SHOW_NAME: u32 = 14;
    pub const NO_AI: u32 = 16;
    pub const SILENT: u32 = 17;
    pub const CLIMB: u32 = 19;
    pub const RESTING: u32 = 23;
    pub const SITTING: u32 = 24;
    pub const ANGRY: u32 = 25;
    pub const INTERESTED: u32 = 26;
    pub const TAMED: u32 = 28;
    pub const SHEARED: u32 = 31;
    pub const GLIDING: u32 = 32;
    pub const BREATHING: u32 = 35;
    pub const SHAKING: u32 = 40;
    pub const HAS_COLLISION: u32 = 48;
    pub const HAS_GRAVITY: u32 = 49;
    pub const FIRE_IMMUNE: u32 = 50;
    pub const SWIMMING: u32 = 57;
    pub const TRUSTING: u32 = 66;
    pub const SLEEPING: u32 = 76;
}

/// Bedrock actor events used for mobs.
pub mod ev {
    pub const HURT: u8 = 2;
    pub const DEATH: u8 = 3;
    pub const START_ATTACKING: u8 = 4;
    pub const TAMING_FAILED: u8 = 6;
    pub const TAMING_SUCCEEDED: u8 = 7;
    pub const SHAKE_WETNESS: u8 = 8;
    pub const EAT_GRASS: u8 = 10;
    pub const ZOMBIE_CONVERTING: u8 = 16;
    pub const START_OFFER_FLOWER: u8 = 19;
    pub const STOP_OFFER_FLOWER: u8 = 20;
    pub const LOVE_HEARTS: u8 = 21;
    pub const VILLAGER_ANGRY: u8 = 22;
    pub const VILLAGER_HAPPY: u8 = 23;
    pub const WITCH_HAT_MAGIC: u8 = 24;
    pub const DEATH_SMOKE_CLOUD: u8 = 61;
    pub const TALISMAN_ACTIVATE: u8 = 65;
    pub const WETNESS_STOP: u8 = 79;
}

/// The Bedrock actor event for a Java entity event, if Bedrock shows one.
pub fn actor_event(java: u8) -> Option<u8> {
    Some(match java {
        3 => ev::DEATH,
        4 => ev::START_ATTACKING,
        6 => ev::TAMING_FAILED,
        7 => ev::TAMING_SUCCEEDED,
        // An ocelot's feeding try (Geyser: smoke and hearts as taming events).
        40 => ev::TAMING_FAILED,
        41 => ev::TAMING_SUCCEEDED,
        8 => ev::SHAKE_WETNESS,
        10 => ev::EAT_GRASS,
        11 => ev::START_OFFER_FLOWER,
        12 | 18 => ev::LOVE_HEARTS,
        13 => ev::VILLAGER_ANGRY,
        14 => ev::VILLAGER_HAPPY,
        15 => ev::WITCH_HAT_MAGIC,
        16 => ev::ZOMBIE_CONVERTING,
        34 => ev::STOP_OFFER_FLOWER,
        35 => ev::TALISMAN_ACTIVATE,
        56 => ev::WETNESS_STOP,
        60 => ev::DEATH_SMOKE_CLOUD,
        _ => return None,
    })
}

/// What a Bedrock client knows about a mob it shows: enough to rebuild a full move.
#[derive(Clone, Copy, Debug)]
pub struct Shown {
    pub ty: u16,
    pub pos: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub head_yaw: f32,
    pub on_ground: bool,
}

/// One entity-metadata key and its type (with the legacy type byte).
fn meta(b: &mut Vec<u8>, key: u32, ty: u32) {
    b.uvar(key);
    b.uvar(ty);
    b.u8(ty as u8);
}

/// Metadata entries in key order: (key, type, value bytes).
struct Meta(Vec<(u32, u32, Vec<u8>)>);

impl Meta {
    fn put(&mut self, k: u32, t: u32, f: impl FnOnce(&mut Vec<u8>)) {
        let mut v = Vec::new();
        f(&mut v);
        self.0.push((k, t, v));
    }
    fn write(mut self, b: &mut Vec<u8>) {
        self.0.sort_by_key(|e| e.0);
        b.uvar(self.0.len() as u32);
        for (k, t, v) in self.0 {
            meta(b, k, t);
            b.extend_from_slice(&v);
        }
    }
}

fn is_baby(d: &Synced) -> bool {
    let t = types::get(d.ty);
    if t.is_a(base::AGEABLEMOB) {
        return d.get(m::AGEABLE_MOB_BABY).as_bool();
    }
    match d.ty {
        ty::ZOMBIE | ty::HUSK | ty::DROWNED | ty::ZOMBIE_VILLAGER | ty::ZOMBIFIED_PIGLIN => d.get(m::ZOMBIE_BABY).as_bool(),
        ty::PIGLIN => d.get(m::PIGLIN_BABY).as_bool(),
        _ => false,
    }
}

/// The scale Bedrock draws a mob at (Geyser: babies at 0.55 of their size).
fn scale(d: &Synced) -> f32 {
    if is_baby(d) { 0.55 } else { 1.0 }
}

/// The whole metadata of a mob, translated from its Java data values.
fn metadata(d: &Synced) -> Meta {
    let t = types::get(d.ty);
    let living = t.has(types::MobType::LIVING);
    let mut flags: u128 = 1 << bf::HAS_COLLISION;
    let mut set = |f: u32, on: bool| {
        if on {
            flags |= 1u128 << f;
        }
    };
    let shared = d.get(m::ENTITY_SHARED_FLAGS).as_byte();
    set(bf::ON_FIRE, shared & flag::ON_FIRE != 0);
    set(bf::SNEAKING, shared & flag::CROUCHING != 0);
    set(bf::SPRINTING, shared & flag::SPRINTING != 0);
    set(bf::SWIMMING, shared & flag::SWIMMING != 0);
    set(bf::INVISIBLE, shared & flag::INVISIBLE != 0);
    set(bf::GLIDING, shared & flag::FALL_FLYING != 0);
    set(bf::HAS_GRAVITY, !d.get(m::ENTITY_NO_GRAVITY).as_bool());
    // The server sends every mob sound, so the client must not play its own.
    set(bf::SILENT, true);
    set(bf::FIRE_IMMUNE, t.has(types::MobType::FIRE_IMMUNE));
    let air = d.get(m::ENTITY_AIR_SUPPLY).as_int();
    if living {
        set(bf::CLIMB, true);
        set(bf::BREATHING, air >= 300);
        set(bf::BABY, is_baby(d));
        set(bf::SLEEPING, d.get(m::ENTITY_POSE).as_int() == crate::game::mob::data::pose::SLEEPING);
        if t.is_a(base::MOB) {
            set(bf::NO_AI, d.get(m::MOB_MOB_FLAGS).as_byte() & mob_flag::NO_AI != 0);
        }
    }
    let name = match d.get(m::ENTITY_CUSTOM_NAME) {
        Value::Text(Some(t)) => {
            let mut s = String::new();
            item::plain_text(t, &mut s);
            Some(s)
        }
        _ => None,
    };
    let visible = d.get(m::ENTITY_CUSTOM_NAME_VISIBLE).as_bool();
    set(bf::SHOW_NAME, name.is_some());
    let mut out = Meta(Vec::new());
    // Per type.
    let mut color = None;
    if d.ty == ty::SHEEP {
        let wool = d.get(m::SHEEP_WOOL).as_byte();
        color = Some(wool & 15);
        set(bf::SHEARED, wool & 16 != 0);
    }
    if t.is_a(base::TAMABLEANIMAL) {
        let f = d.get(m::TAMABLE_ANIMAL_FLAGS).as_byte();
        set(bf::SITTING, f & 1 != 0);
        set(bf::TAMED, f & 4 != 0);
    }
    if d.ty == ty::WOLF {
        // Geyser shows the collar colour on COLOR; anger ends are game times, and a calm
        // wolf has -1 (stopBeingAngry), so any other value is shown as angry.
        set(bf::INTERESTED, d.get(m::WOLF_INTERESTED).as_bool());
        set(bf::ANGRY, !matches!(d.get(m::WOLF_ANGER_END_TIME), Value::Long(-1) | Value::Long(0)));
        color = Some(d.get(m::WOLF_COLLAR_COLOR).as_int() as u8 & 15);
    }
    if d.ty == ty::CAT || d.ty == ty::OCELOT {
        // Stalking cats crouch (a pose, not the shift flag); Bedrock's feline models
        // animate from the sneaking flag.
        set(bf::SNEAKING, d.get(m::ENTITY_POSE).as_int() == crate::game::mob::data::pose::CROUCHING);
    }
    if d.ty == ty::OCELOT {
        set(bf::TRUSTING, d.get(m::OCELOT_TRUSTING).as_bool());
    }
    if matches!(d.ty, ty::ZOMBIE | ty::HUSK | ty::DROWNED | ty::ZOMBIE_VILLAGER) {
        // Bedrock zombies shake (is_shaking) while they turn into drowned or frostbites.
        let converting = d.get(m::ZOMBIE_DROWNED_CONVERSION).as_bool() || d.get(m::ZOMBIE_FROSTBITE_CONVERSION).as_bool();
        set(bf::SHAKING, converting);
    }
    let mut variant = None;
    if d.ty == ty::PARROT {
        variant = Some(d.get(m::PARROT_VARIANT).as_int());
    }
    if d.ty == ty::CAT {
        // Geyser: lying is RESTING; Bedrock numbers cat variants its own way; wild cats
        // get no collar colour (or they show a red one).
        set(bf::RESTING, d.get(m::CAT_IS_LYING).as_bool());
        let name = crate::game::mob::kinds::animal::variant_name("cat_variant", d.get(m::CAT_VARIANT).as_int()).unwrap_or("black");
        variant = Some(match name {
            "white" => 0,
            "black" => 1,
            "red" => 2,
            "siamese" => 3,
            "british_shorthair" => 4,
            "calico" => 5,
            "persian" => 6,
            "ragdoll" => 7,
            "tabby" => 8,
            "all_black" => 9,
            "jellie" => 10,
            _ => 1,
        });
        if d.get(m::TAMABLE_ANIMAL_FLAGS).as_byte() & 4 != 0 {
            color = Some(d.get(m::CAT_COLLAR_COLOR).as_int() as u8 & 15);
        }
    }
    out.put(key::FLAGS, META_T_I64, |b| b.zz64(flags as u64 as i64));
    let two = (flags >> 64) as u64 as i64;
    if two != 0 {
        out.put(key::FLAGS_TWO, META_T_I64, |b| b.zz64(two));
    }
    if let Some(v) = variant {
        out.put(key::VARIANT, META_T_I32, |b| b.zz32(v));
    }
    if let Some(c) = color {
        out.put(key::COLOR, META_T_BYTE, |b| b.u8(c));
    }
    out.put(key::NAME, META_T_STRING, |b| b.str(name.as_deref().unwrap_or("")));
    out.put(key::ALWAYS_SHOW_NAME, META_T_BYTE, |b| b.u8(visible as u8));
    out.put(key::AIR, META_T_I16, |b| b.i16_le(air.clamp(-32768, 32767) as i16));
    out.put(key::MAX_AIR, META_T_I16, |b| b.i16_le(300));
    let s = scale(d);
    out.put(key::SCALE, META_T_F32, |b| b.f32_le(s));
    out.put(key::WIDTH, META_T_F32, |b| b.f32_le(t.width * s));
    out.put(key::HEIGHT, META_T_F32, |b| b.f32_le(t.height * s));
    out
}

/// AddActor for a mob, followed by what pairing sends (equipment). The caller checks the
/// type has a Bedrock identifier.
pub fn add_actor(s: &MobSpawn) -> Vec<(u32, Vec<u8>)> {
    let t = types::get(s.ty);
    let mut b = Vec::with_capacity(256);
    b.zz64(s.id as i64);
    b.uvar64(s.id as u64);
    b.str(t.bedrock);
    b.vec3(s.pos[0] as f32, s.pos[1] as f32, s.pos[2] as f32);
    b.vec3(s.vel[0] as f32, s.vel[1] as f32, s.vel[2] as f32);
    b.f32_le(s.pitch);
    b.f32_le(s.yaw);
    b.f32_le(s.head_yaw);
    b.f32_le(s.yaw); // body yaw
    if t.has(types::MobType::LIVING) {
        b.uvar(1);
        b.str("minecraft:health");
        b.f32_le(0.0);
        b.f32_le(s.health.max(0.0).ceil());
        b.f32_le(s.max_health);
    } else {
        b.uvar(0);
    }
    metadata(&s.data).write(&mut b);
    b.uvar(0); // int properties
    b.uvar(0); // float properties
    b.uvar(s.passengers.len() as u32);
    for (i, p) in s.passengers.iter().enumerate() {
        b.zz64(s.id as i64);
        b.zz64(*p as i64);
        b.u8(if i == 0 { 1 } else { 2 }); // rider / passenger
        b.bool(false); // immediate
        b.bool(i == 0); // rider initiated
        b.f32_le(0.0); // vehicle angular velocity
    }
    b.bool(false); // not riding a block
    let mut out = vec![(ADD_ACTOR, b)];
    if s.equipment.iter().any(|i| !i.is_empty()) {
        out.extend(equipment(s.id, &s.equipment));
    }
    out
}

/// A parrot on a player's shoulder as Bedrock draws it (Bedrock has no shoulder parrots;
/// Geyser does the same): a parrot actor sitting left or right on the player. Returns the
/// AddActor and the SetEntityLink that seats it; clients need a moment between the two when
/// the player is new to them.
pub fn shoulder_parrot(actor: i32, player: i32, variant: u8, left: bool, pos: [f32; 3]) -> (Vec<u8>, Vec<u8>) {
    let mut data = crate::game::mob::data::Data::new(ty::PARROT);
    data.set_int(m::PARROT_VARIANT, variant as i32);
    let mut meta = metadata(&data.snapshot());
    let side = if left { 0.4 } else { -0.4 };
    meta.put(key::SEAT_OFFSET, META_T_VEC3, |b| b.vec3(side, -0.22, -0.1));
    meta.put(key::SEAT_LOCK_RIDER_ROTATION, META_T_BYTE, |b| b.u8(1));
    let mut b = Vec::with_capacity(160);
    b.zz64(actor as i64);
    b.uvar64(actor as u64);
    b.str(types::get(ty::PARROT).bedrock);
    b.vec3(pos[0], pos[1], pos[2]);
    b.vec3(0.0, 0.0, 0.0);
    for _ in 0..4 {
        b.f32_le(0.0); // pitch, yaw, head yaw, body yaw
    }
    b.uvar(1);
    b.str("minecraft:health");
    b.f32_le(0.0);
    b.f32_le(6.0);
    b.f32_le(6.0);
    meta.write(&mut b);
    b.uvar(0); // int properties
    b.uvar(0); // float properties
    b.uvar(0); // links (sent on their own)
    b.bool(false); // not riding a block
    let mut link = Vec::with_capacity(24);
    link.zz64(player as i64);
    link.zz64(actor as i64);
    link.u8(if left { 1 } else { 2 }); // rider / passenger
    link.bool(false); // immediate
    link.bool(false); // rider initiated
    link.f32_le(0.0); // vehicle angular velocity
    (b, link)
}

/// MobEquipment (hands) and MobArmourEquipment for a mob's equipment.
fn equipment(id: i32, eq: &[ItemStack; slot::COUNT]) -> Vec<(u32, Vec<u8>)> {
    let mut out = Vec::new();
    for (hand, window) in [(slot::MAINHAND, 0u8), (slot::OFFHAND, 119u8)] {
        let mut b = Vec::new();
        b.uvar64(id as u64);
        item::write_instance(&mut b, &eq[hand], 0);
        b.u8(0);
        b.u8(0);
        b.u8(window);
        out.push((MOB_EQUIPMENT, b));
    }
    let mut b = Vec::new();
    b.uvar64(id as u64);
    for s in [slot::HEAD, slot::CHEST, slot::LEGS, slot::FEET, slot::BODY] {
        item::write_instance(&mut b, &eq[s], 0);
    }
    out.push((MOB_ARMOUR_EQUIPMENT, b));
    out
}

/// A full move (MoveActorAbsolute) to where the client should now show the mob.
fn move_absolute(id: i32, s: &Shown, teleport: bool) -> (u32, Vec<u8>) {
    let mut b = Vec::with_capacity(24);
    b.uvar64(id as u64);
    b.u8(s.on_ground as u8 | if teleport { 2 } else { 0 });
    b.vec3(s.pos[0] as f32, s.pos[1] as f32, s.pos[2] as f32);
    b.u8(byte_angle(s.pitch));
    b.u8(byte_angle(s.yaw));
    b.u8(byte_angle(s.head_yaw));
    (MOVE_ACTOR_ABSOLUTE, b)
}

fn byte_angle(deg: f32) -> u8 {
    (deg.rem_euclid(360.0) / (360.0 / 256.0)) as u8
}

/// The Bedrock packets for one tracked change. `shown` is the client's picture of the mob,
/// kept up to date here.
pub fn update(u: &MobUpdate, shown: &mut Shown, out: &mut Vec<(u32, Vec<u8>)>) {
    match u {
        MobUpdate::Move { id, to, pos, rot, sync, yaw, pitch, head_yaw, on_ground, .. } => {
            if *pos || *sync {
                shown.pos = *to;
            }
            if *rot || *sync {
                shown.yaw = *yaw;
                shown.pitch = *pitch;
            }
            if *sync {
                shown.head_yaw = *head_yaw;
            }
            shown.on_ground = *on_ground;
            out.push(move_absolute(*id, shown, *sync));
        }
        MobUpdate::Head { id, head_yaw } => {
            shown.head_yaw = *head_yaw;
            out.push(move_absolute(*id, shown, false));
        }
        MobUpdate::Motion { id, vel } => {
            let mut b = Vec::new();
            b.uvar64(*id as u64);
            b.vec3(vel[0] as f32, vel[1] as f32, vel[2] as f32);
            b.uvar64(0);
            out.push((SET_ACTOR_MOTION, b));
        }
        MobUpdate::Data { id, data, health, max_health, .. } => {
            let mut b = Vec::new();
            b.uvar64(*id as u64);
            metadata(data).write(&mut b);
            b.uvar(0);
            b.uvar(0);
            b.uvar64(0);
            out.push((SET_ACTOR_DATA, b));
            if types::get(data.ty).has(types::MobType::LIVING) {
                out.push(health_attr(*id, *health, *max_health));
            }
        }
        MobUpdate::Attributes { .. } => {}
        MobUpdate::Equipment { id, slots } => {
            let _ = (id, slots); // pairing sends the full set; changes come with mob types that hold items
        }
        MobUpdate::Event { id, event } => {
            if let Some(e) = actor_event(*event) {
                out.push(actor_event_packet(*id, e));
            }
        }
        MobUpdate::Damage { id, .. } => out.push(actor_event_packet(*id, ev::HURT)),
        MobUpdate::Swing { id, .. } => {
            let mut b = Vec::new();
            b.u8(1); // swing arm
            b.uvar64(*id as u64);
            b.f32_le(0.0);
            b.bool(false);
            b.u8(0);
            out.push((ANIMATE, b));
        }
        MobUpdate::Passengers { .. } => {}
    }
}

fn actor_event_packet(id: i32, event: u8) -> (u32, Vec<u8>) {
    let mut b = Vec::new();
    b.uvar64(id as u64);
    b.u8(event);
    b.zz32(0);
    b.bool(false);
    (ACTOR_EVENT, b)
}

fn health_attr(id: i32, health: f32, max: f32) -> (u32, Vec<u8>) {
    let mut b = Vec::new();
    b.uvar64(id as u64);
    b.uvar(1);
    b.f32_le(0.0);
    b.f32_le(max);
    b.f32_le(health.max(0.0).ceil());
    b.f32_le(0.0);
    b.f32_le(max);
    b.f32_le(max);
    b.str("minecraft:health");
    b.uvar(0);
    b.uvar64(0);
    (UPDATE_ATTRIBUTES, b)
}

/// LevelSoundEvent for a mob's own sound (played by actor identifier, like vanilla Bedrock).
/// `extra` is the block a step sound is for (network block id), -1 otherwise.
pub fn sound(name: &str, pos: [f64; 3], extra: i32, entity: &str, baby: bool) -> (u32, Vec<u8>) {
    let mut b = Vec::new();
    b.str(name);
    b.vec3(pos[0] as f32, pos[1] as f32, pos[2] as f32);
    b.zz32(extra);
    b.str(if entity.is_empty() { ":" } else { entity });
    b.bool(baby);
    b.bool(false); // relative volume
    b.i64_le(-1);
    b.bool(false); // no separate firing position
    (LEVEL_SOUND_EVENT, b)
}
