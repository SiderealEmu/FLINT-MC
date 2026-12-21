//! Telling clients about mobs: what a viewer gets when a mob comes into view and what
//! changed each tick, as edition-neutral updates (a port of vanilla `ServerEntity`).
//! Connections turn these into Java or Bedrock packets.

use super::attrs::Modifier;
use super::data::Synced;
use super::{Mob, MobType, slot};
use crate::game::{DamageKind, ItemStack};
use std::sync::Arc;
use uuid::Uuid;

/// Everything a client needs to show a mob (vanilla `sendPairingData`).
#[derive(Clone, Debug)]
pub struct MobSpawn {
    pub id: i32,
    pub uuid: Uuid,
    pub ty: u16,
    /// The position base (later Java deltas are relative to it).
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub head_yaw: f32,
    pub body_yaw: f32,
    pub on_ground: bool,
    pub data: Arc<Synced>,
    pub attrs: Vec<(u8, f64, Vec<Modifier>)>,
    pub equipment: Box<[ItemStack; slot::COUNT]>,
    pub vehicle: Option<i32>,
    pub passengers: Vec<i32>,
    /// The passengers' seats (see `MobUpdate::Passengers`), filled in by the simulation.
    pub seats: Vec<[f32; 3]>,
    /// When riding: the vehicle's passengers (vanilla pairing of a passenger resends its
    /// vehicle's SET_PASSENGERS) and their seats.
    pub vehicle_passengers: Vec<i32>,
    pub vehicle_seats: Vec<[f32; 3]>,
    pub health: f32,
    pub max_health: f32,
    pub baby: bool,
    /// The spawn packet's `data` (a projectile's owner id).
    pub spawn_data: i32,
    /// Who holds its lead (the pairing's `SET_ENTITY_LINK`).
    pub leash: Option<i32>,
}

/// One change to a mob that its viewers need to hear about.
#[derive(Debug)]
pub enum MobUpdate {
    /// Moved and/or turned. `from` is the base the move is relative to (Java), `to` the
    /// new position; `sync` asks for an absolute position (Java `ENTITY_POSITION_SYNC`).
    Move {
        id: i32,
        from: [f64; 3],
        to: [f64; 3],
        pos: bool,
        rot: bool,
        sync: bool,
        yaw: f32,
        pitch: f32,
        head_yaw: f32,
        on_ground: bool,
    },
    Head {
        id: i32,
        head_yaw: f32,
    },
    Motion {
        id: i32,
        vel: [f64; 3],
    },
    /// Data values that changed (bits of `dirty`) and the whole current set.
    Data {
        id: i32,
        data: Arc<Synced>,
        dirty: u64,
        health: f32,
        max_health: f32,
    },
    Attributes {
        id: i32,
        list: Vec<(u8, f64, Vec<Modifier>)>,
    },
    Equipment {
        id: i32,
        slots: Vec<(u8, ItemStack)>,
    },
    /// A vanilla entity event (Java `ENTITY_EVENT` id).
    Event {
        id: i32,
        event: u8,
    },
    /// Finished drinking a potion or milk (Bedrock only: Java has no event for it).
    Drank {
        id: i32,
        milk: bool,
    },
    /// An attack Bedrock shows as an actor event and Java not at all (a vex's charge).
    BedrockAttack {
        id: i32,
    },
    /// Took damage (Java `DAMAGE_EVENT`, Bedrock hurt animation).
    Damage {
        id: i32,
        kind: DamageKind,
        attacker: Option<i32>,
        direct: Option<i32>,
        pos: Option<[f64; 3]>,
    },
    /// Swung an arm (0 main hand, 3 off hand as Java `ANIMATE` actions).
    Swing {
        id: i32,
        action: u8,
    },
    /// Who rides the mob now. `seats`: each passenger's place on it in the mob's own frame
    /// (seat minus the passenger's attachment point; Bedrock seat offsets), filled in by the
    /// simulation.
    Passengers {
        id: i32,
        list: Vec<i32>,
        seats: Vec<[f32; 3]>,
    },
    /// Where a flying projectile is this tick, for clients that don't fly projectiles
    /// themselves between tracker updates (Bedrock; Java clients ignore it).
    Flight {
        id: i32,
        pos: [f64; 3],
        yaw: f32,
        pitch: f32,
    },
    /// Who holds its lead now, if anyone (Java `SET_ENTITY_LINK`).
    Leash {
        id: i32,
        holder: Option<i32>,
    },
    /// The way an experiment cart went since the last update (Java
    /// `MOVE_MINECART_ALONG_TRACK`; Bedrock shows it where the last stretch ends).
    CartSteps {
        id: i32,
        steps: Vec<super::vehicle::minecart::CartStep>,
    },
}

impl MobUpdate {
    pub fn id(&self) -> i32 {
        match self {
            MobUpdate::Move { id, .. }
            | MobUpdate::Head { id, .. }
            | MobUpdate::Motion { id, .. }
            | MobUpdate::Data { id, .. }
            | MobUpdate::Attributes { id, .. }
            | MobUpdate::Equipment { id, .. }
            | MobUpdate::Event { id, .. }
            | MobUpdate::Drank { id, .. }
            | MobUpdate::BedrockAttack { id }
            | MobUpdate::Damage { id, .. }
            | MobUpdate::Swing { id, .. }
            | MobUpdate::Passengers { id, .. }
            | MobUpdate::Flight { id, .. }
            | MobUpdate::Leash { id, .. }
            | MobUpdate::CartSteps { id, .. } => *id,
        }
    }
}

/// `Mth.packDegrees`.
pub fn pack_degrees(a: f32) -> u8 {
    (a * 256.0 / 360.0).floor() as i32 as u8
}

/// What a mob's viewers were last told (vanilla `ServerEntity` state).
#[derive(Clone, Debug, Default)]
pub struct Tracker {
    pub base: [f64; 3],
    pub yaw: u8,
    pub pitch: u8,
    pub head: u8,
    pub vel: [f64; 3],
    pub ticks: i32,
    pub teleport_delay: i32,
    pub was_on_ground: bool,
    pub was_riding: bool,
    pub passengers: Vec<i32>,
    /// `needsSync`: send position and motion now (teleports, knockback).
    pub force: bool,
    /// `syncVelocity`/`hurtMarked`: send the velocity at the end of this tick.
    pub sync_velocity: bool,
    /// Started (the first `start` call sets the base).
    pub started: bool,
    /// Entity events for the viewers once they have the mob (`spawnAnim` on a new mob).
    pub events: Vec<u8>,
    /// The equipment changed since the viewers were told (`detectEquipmentUpdates`).
    pub equipment: bool,
    /// The lead was tied, moved to another holder or taken off.
    pub leash: bool,
}

impl Tracker {
    /// Begin tracking at the mob's current state (the `ServerEntity` constructor).
    pub fn start(m: &Mob) -> Tracker {
        Tracker {
            base: tracked_pos(m),
            yaw: pack_degrees(m.yaw),
            pitch: pack_degrees(m.pitch),
            head: pack_degrees(m.head_yaw),
            vel: m.vel,
            ticks: 0,
            teleport_delay: 0,
            was_on_ground: m.on_ground,
            was_riding: false,
            passengers: m.passengers.clone(),
            force: false,
            sync_velocity: false,
            started: true,
            events: Vec::new(),
            equipment: false,
            leash: false,
        }
    }
}

/// The position clients follow (`Entity.trackingPosition`): the entity's own, except that
/// item frames and paintings report the block they hang in.
#[inline]
fn tracked_pos(m: &Mob) -> [f64; 3] {
    if m.t.is_a(super::types_gen::base::BLOCKATTACHEDENTITY) { super::decor::tracking_pos(m) } else { m.pos }
}

/// What a new viewer gets (`sendPairingData`).
pub fn spawn(m: &Mob) -> MobSpawn {
    let t = &m.tracker;
    MobSpawn {
        id: m.id,
        uuid: m.uuid,
        ty: m.ty,
        pos: t.base,
        vel: m.vel,
        yaw: t.yaw as f32 * 360.0 / 256.0,
        // The byte is signed: a mob looking up is shown at -14 degrees, not 346 (Bedrock
        // takes the angle as it comes).
        pitch: t.pitch as i8 as f32 * 360.0 / 256.0,
        head_yaw: t.head as f32 * 360.0 / 256.0,
        body_yaw: m.body_yaw,
        on_ground: m.on_ground,
        data: m.data.snapshot(),
        attrs: if m.t.has(MobType::LIVING) { m.attrs.sync_list(m.t, true) } else { Vec::new() },
        equipment: Box::new(m.equipment.clone()),
        vehicle: m.vehicle,
        passengers: m.passengers.clone(),
        seats: Vec::new(),
        vehicle_passengers: Vec::new(),
        vehicle_seats: Vec::new(),
        health: m.health,
        max_health: m.max_health(),
        baby: m.is_baby(),
        spawn_data: m.b.spawn_data(m),
        leash: m.leash.as_ref().and_then(|l| l.holder()),
    }
}

/// `ServerEntity.sendChanges`: the updates for this tick (empty when nothing changed).
pub fn changes(m: &mut Mob, out: &mut Vec<MobUpdate>) {
    if !m.tracker.started {
        m.tracker = Tracker::start(m);
    }
    // Nobody saw it before this pass: what it has now came along with its spawn.
    let first = m.tracker.ticks == 0;
    for event in std::mem::take(&mut m.tracker.events) {
        out.push(MobUpdate::Event { id: m.id, event });
    }
    // `handleEquipmentChanges`: what a mob spawned with came along with it, so only a later
    // change is sent. Every slot goes (vanilla sends the changed ones; clients end up the same).
    if std::mem::take(&mut m.tracker.equipment) && m.tracker.ticks > 0 {
        out.push(MobUpdate::Equipment { id: m.id, slots: m.equipment.iter().enumerate().map(|(s, item)| (s as u8, item.clone())).collect() });
    }
    if m.passengers != m.tracker.passengers {
        m.tracker.passengers = m.passengers.clone();
        out.push(MobUpdate::Passengers { id: m.id, list: m.passengers.clone(), seats: Vec::new() });
    }
    let cur = tracked_pos(m);
    let interval = m.t.interval;
    let periodic = interval < i32::MAX as u32 && interval > 0 && m.tracker.ticks % interval as i32 == 0;
    let data_dirty = m.data.dirty != 0 || m.data.riding_dirty || (m.attrs.changed & super::attrs::SYNCABLE) != 0;
    if m.tracker.force || periodic || data_dirty {
        let yaw_n = pack_degrees(m.yaw);
        let pitch_n = pack_degrees(m.pitch);
        let rot = yaw_n != m.tracker.yaw || pitch_n != m.tracker.pitch;
        if m.vehicle.is_some() {
            if rot {
                out.push(MobUpdate::Move {
                    id: m.id,
                    from: m.tracker.base,
                    to: cur,
                    pos: false,
                    rot: true,
                    sync: false,
                    yaw: m.yaw,
                    pitch: m.pitch,
                    head_yaw: m.head_yaw,
                    on_ground: m.on_ground,
                });
                m.tracker.yaw = yaw_n;
                m.tracker.pitch = pitch_n;
            }
            m.tracker.base = cur;
            dirty_data(m, out);
            m.tracker.was_riding = true;
        } else if super::vehicle::minecart::cart(m).is_some_and(|c| c.experimental) {
            cart_steps(m, cur, yaw_n, pitch_n, rot, out);
        } else {
            m.tracker.teleport_delay += 1;
            let d = [cur[0] - m.tracker.base[0], cur[1] - m.tracker.base[1], cur[2] - m.tracker.base[2]];
            let moved = d[0] * d[0] + d[1] * d[1] + d[2] * d[2] >= 7.6293945E-6f32 as f64;
            let send_pos = moved || m.tracker.ticks % 60 == 0;
            let pkt = move_packet(m, cur, yaw_n, pitch_n, send_pos, rot);
            let gliding = m.data.flag(super::types_gen::meta::ENTITY_SHARED_FLAGS, super::data::flag::FALL_FLYING);
            if m.tracker.force || m.t.has(MobType::DELTAS) || gliding {
                let v = m.vel;
                let l = m.tracker.vel;
                let dd = (v[0] - l[0]).powi(2) + (v[1] - l[1]).powi(2) + (v[2] - l[2]).powi(2);
                if dd > 1.0e-7 || (dd > 0.0 && v[0] * v[0] + v[1] * v[1] + v[2] * v[2] == 0.0) {
                    m.tracker.vel = v;
                    out.push(MobUpdate::Motion { id: m.id, vel: v });
                }
            }
            if let Some(p) = pkt {
                let (has_pos, has_rot, sync) = match &p {
                    MobUpdate::Move { pos, rot, sync, .. } => (*pos, *rot, *sync),
                    _ => (false, false, false),
                };
                out.push(p);
                dirty_data(m, out);
                if has_pos {
                    m.tracker.base = cur;
                }
                if has_rot {
                    m.tracker.yaw = yaw_n;
                    m.tracker.pitch = pitch_n;
                }
                if sync {
                    m.tracker.head = pack_degrees(m.head_yaw);
                }
            } else {
                dirty_data(m, out);
            }
            m.tracker.was_riding = false;
        }
        let head = pack_degrees(m.head_yaw);
        if head != m.tracker.head {
            out.push(MobUpdate::Head { id: m.id, head_yaw: m.head_yaw });
            m.tracker.head = head;
        }
        m.tracker.force = false;
    }
    m.tracker.ticks += 1;
    if m.tracker.sync_velocity {
        m.tracker.sync_velocity = false;
        out.push(MobUpdate::Motion { id: m.id, vel: m.vel });
    }
    // `setLeashedTo` and `dropLeash` tell the viewers at once (after the data, where
    // Bedrock clients have the holder). A lead it was first shown with needs no second word.
    if std::mem::take(&mut m.tracker.leash) && !first {
        out.push(MobUpdate::Leash { id: m.id, holder: m.leash.as_ref().and_then(|l| l.holder()) });
    }
}

/// `handleMinecartPosRot`: an experiment cart sends the stretches it went, or (when it went
/// none and something changed) where it is now as one stretch.
fn cart_steps(m: &mut Mob, cur: [f64; 3], yaw_n: u8, pitch_n: u8, rot: bool, out: &mut Vec<MobUpdate>) {
    dirty_data(m, out);
    let id = m.id;
    let (pos, vel, yaw, pitch) = (m.pos, m.vel, m.yaw, m.pitch);
    let Some(c) = super::vehicle::minecart::cart_mut(m) else { return };
    let steps = std::mem::take(&mut c.steps);
    if steps.is_empty() {
        let l = m.tracker.vel;
        let dd = (vel[0] - l[0]).powi(2) + (vel[1] - l[1]).powi(2) + (vel[2] - l[2]).powi(2);
        let b = m.tracker.base;
        let d = [cur[0] - b[0], cur[1] - b[1], cur[2] - b[2]];
        let moved = d[0] * d[0] + d[1] * d[1] + d[2] * d[2] >= 7.6293945E-6f32 as f64;
        if moved || m.tracker.ticks % 60 == 0 || rot || dd > 1.0e-7 {
            out.push(MobUpdate::CartSteps { id, steps: vec![super::vehicle::minecart::CartStep { pos, vel, yaw, pitch, weight: 1.0 }] });
        }
    } else {
        out.push(MobUpdate::CartSteps { id, steps });
    }
    m.tracker.yaw = yaw_n;
    m.tracker.pitch = pitch_n;
    m.tracker.base = pos;
}

/// `createMovePacket`.
fn move_packet(m: &mut Mob, cur: [f64; 3], yaw_n: u8, pitch_n: u8, send_pos: bool, rot: bool) -> Option<MobUpdate> {
    let mk = |m: &Mob, pos: bool, rot: bool, sync: bool| MobUpdate::Move {
        id: m.id,
        from: m.tracker.base,
        to: cur,
        pos,
        rot,
        sync,
        yaw: m.yaw,
        pitch: m.pitch,
        head_yaw: m.head_yaw,
        on_ground: m.on_ground,
    };
    let _ = (yaw_n, pitch_n);
    if m.tracker.teleport_delay > 400 || m.tracker.was_riding || m.tracker.was_on_ground != m.on_ground {
        m.tracker.was_on_ground = m.on_ground;
        m.tracker.teleport_delay = 0;
        return Some(mk(m, true, true, true));
    }
    if send_pos {
        let enc = |v: f64| (v * 4096.0).round() as i64;
        let b = m.tracker.base;
        let d = [enc(cur[0]) - enc(b[0]), enc(cur[1]) - enc(b[1]), enc(cur[2]) - enc(b[2])];
        if d.iter().any(|&x| !(-32768..=32767).contains(&x)) {
            return Some(mk(m, true, true, true));
        }
        return Some(mk(m, true, rot, false));
    }
    rot.then(|| mk(m, false, true, false))
}

/// `sendDirtyEntityData`: changed data values and syncable attributes.
fn dirty_data(m: &mut Mob, out: &mut Vec<MobUpdate>) {
    let riding = m.data.riding_dirty;
    let dirty = m.data.take_dirty();
    if dirty != 0 || riding {
        out.push(MobUpdate::Data { id: m.id, data: m.data.snapshot(), dirty, health: m.health, max_health: m.max_health() });
    }
    let changed = m.attrs.changed & super::attrs::SYNCABLE;
    if changed != 0 && m.t.has(MobType::LIVING) {
        out.push(MobUpdate::Attributes { id: m.id, list: m.attrs.sync_changed() });
    }
    m.attrs.changed = 0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mob_looking_up_is_shown_looking_up() {
        let mut m = Mob::new(super::super::types_gen::id::WOLF, 1, [0.5, -60.0, 0.5], super::super::SpawnReason::Triggered);
        m.pitch = -14.0;
        m.tracker.pitch = pack_degrees(m.pitch);
        let s = spawn(&m);
        assert!((s.pitch - -14.0625).abs() < 1e-4, "{}", s.pitch);
        assert_eq!(pack_degrees(s.pitch), m.tracker.pitch);
        m.tracker.pitch = pack_degrees(30.0);
        assert!((spawn(&m).pitch - 29.53125).abs() < 1e-4);
    }
}
