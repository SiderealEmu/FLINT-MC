//! What Java clients are told of where items, orbs, falling blocks and lit TNT are: vanilla
//! `ServerEntity` for the light entities (mobs have theirs in mob/track.rs). Clients move them by
//! themselves the way the server does, so they hear of them only every 20 ticks (TNT 10), and at
//! once when something they cannot know of pushed them.
//!
//! Left out on purpose: vanilla also says where TNT is every single tick, only because its fuse
//! goes down, and where an item in water or lava is. Clients count that fuse and drift along the
//! same currents by themselves.

use super::*;
use crate::game::mob::track::{MobUpdate, Path, pack_degrees};

/// Within so many ticks every Bedrock player has been told where a thing is that moved.
pub(crate) const ROUND: u8 = 6;

/// Every how many ticks a Bedrock player is told of a thing so many blocks away (squared). Mojang's
/// server says it every (blocks / 11) ticks, 6 at most; here only every 1, 2, 3 or 6, so that what
/// is due comes in the same ticks.
pub(crate) fn pace(blocks_sq: f64) -> u8 {
    match blocks_sq {
        d if d < 22.0 * 22.0 => 1,
        d if d < 33.0 * 33.0 => 2,
        d if d < 66.0 * 66.0 => 3,
        _ => ROUND,
    }
}

/// What a light entity's Java viewers were last told.
#[derive(Clone, Debug, Default)]
pub(super) struct Told {
    /// Moves are told relative to this, and newcomers are shown it here (`VecDeltaCodec`).
    pub base: [f64; 3],
    /// Its motion as last told (`lastSentMovement`).
    pub vel: [f64; 3],
    pub yaw: u8,
    pub pitch: u8,
    ground: bool,
    riding: bool,
    /// Something clients cannot know of moved it, or its data changed (`needsSync`).
    pub due: bool,
    /// It bounced off something (`syncPosition`).
    pub bounced: bool,
    /// It was hurt: its motion is told at the end of the tick (`markHurt`).
    pub hurt: bool,
    /// Its last move ended at something below or above, and beside it.
    pub hit: [bool; 2],
    /// It was in water or lava.
    pub wet: bool,
    ticks: i32,
    /// `teleportDelay`.
    delay: u16,
}

/// `VecDeltaCodec.encode`.
fn enc(v: f64) -> i64 {
    (v * 4096.0 + 0.5).floor() as i64
}

/// `VecDeltaCodec.encodingPrecisionLoss`.
fn lossy(v: f64) -> bool {
    enc(v) as f64 / 4096.0 != v
}

impl Entity {
    /// It is new in the world: from here on its viewers are told how it goes.
    pub(super) fn track_from_here(&mut self) {
        (self.kept_pos, self.last_move) = (self.pos, (self.pos, 0));
        self.told = Told { base: self.pos, vel: self.vel, yaw: pack_degrees(self.rot[0]), pitch: pack_degrees(self.rot[1]), ground: self.on_ground, ..Told::default() };
    }

    /// Its data changed: what clients are to know of it, and that it is time to say where it is.
    pub(super) fn changed(&mut self, id: i32) -> EntitySnapshot {
        self.told.due = true;
        self.snapshot(id)
    }

    /// `ServerEntity.sendChanges`.
    fn tell(&mut self, out: &mut Vec<MobUpdate>) {
        self.tell_moves(out);
        if std::mem::take(&mut self.told.hurt) {
            out.push(MobUpdate::Motion { id: self.listed.id, vel: self.vel });
        }
    }

    fn tell_moves(&mut self, out: &mut Vec<MobUpdate>) {
        let id = self.listed.id;
        let interval = if matches!(self.body, Body::Tnt(_)) { 10 } else { 20 };
        if std::mem::take(&mut self.told.bounced) {
            self.told.ticks = self.told.ticks / interval * interval + interval;
        }
        let ticks = self.told.ticks;
        self.told.ticks += 1;
        if !std::mem::take(&mut self.told.due) && ticks % interval != 0 {
            return;
        }
        let (rides, on_ground, ty) = (self.rides(), self.on_ground, self.ty());
        let (to, vel, [yaw, pitch]) = (self.pos, self.vel, self.rot);
        let t = &mut self.told;
        let (yaw_n, pitch_n) = (pack_degrees(yaw), pack_degrees(pitch));
        let turned = (yaw_n, pitch_n) != (t.yaw, t.pitch);
        let from = t.base;
        let tell = |pos: bool, rot: bool, sync: bool| MobUpdate::Move { id, ty, from, to, pos, rot, sync, near: false, yaw, pitch, head_yaw: 0.0, on_ground, path: Default::default() };
        if rides {
            if turned {
                out.push(tell(false, true, false));
                (t.yaw, t.pitch) = (yaw_n, pitch_n);
            }
            t.base = to;
            t.riding = true;
            return;
        }
        t.delay += 1;
        // `createMovePacket`
        let d: [i64; 3] = std::array::from_fn(|k| enc(to[k]) - enc(from[k]));
        let far = d.iter().any(|d| !(-32768..=32767).contains(d));
        let [v_hit, h_hit] = t.hit;
        let precise = matches!(self.body, Body::Item { .. }) && {
            let (x, z) = (d[0] as i16 != 0, d[2] as i16 != 0);
            v_hit && (x && lossy(to[0]) || z && lossy(to[2])) || h_hit && (x && lossy(to[2]) || z && lossy(to[0]))
        };
        let gone = (0..3).map(|k| (to[k] - from[k]).powi(2)).sum::<f64>() >= 7.6293945e-6_f32 as f64;
        let told = if t.delay > 400 || std::mem::take(&mut t.riding) || t.ground != on_ground {
            t.ground = on_ground;
            t.delay = 0;
            Some(tell(true, true, true))
        } else if gone || ticks % 60 == 0 {
            Some(if far || precise { tell(true, true, true) } else { tell(true, turned, false) })
        } else {
            turned.then(|| tell(false, true, false))
        };
        let dv: f64 = (0..3).map(|k| (vel[k] - t.vel[k]).powi(2)).sum();
        if dv > 1.0e-7 || dv > 0.0 && vel == [0.0; 3] {
            t.vel = vel;
            out.push(MobUpdate::Motion { id, vel });
        }
        if let Some(MobUpdate::Move { pos, rot, .. }) = &told {
            if *pos {
                t.base = to;
            }
            if *rot {
                (t.yaw, t.pitch) = (yaw_n, pitch_n);
            }
        }
        out.extend(told);
    }
}

impl Sim {
    /// Once a tick, after everybody's turn and after newcomers were shown what is there.
    pub(super) fn track_lights(&mut self) {
        let mut out = Vec::new();
        for e in self.entities.secretly_mut() {
            e.tell(&mut out);
        }
        if !out.is_empty() {
            out.sort_by_key(|u| u.id());
            self.broadcast(Event::LightUpdates(out.into()));
        }
        self.tell_bedrock_moves();
    }

    /// A Bedrock client leaves such a thing where the last packet put it: it is told of every
    /// move in its tick, and of far things every few ticks, as Mojang's server does. What has come
    /// to rest is named until everybody has had a turn. Recordings are told now and then.
    fn tell_bedrock_moves(&mut self) {
        let watched = self.players.values().any(|p| p.snap.edition == Edition::Bedrock);
        let (mut moved, mut kept) = (Vec::new(), Vec::new());
        for e in self.entities.secretly_mut() {
            // (Riders go where their mount goes.)
            if e.rides() {
                e.last_move = (e.pos, self.tick as u32);
                continue;
            }
            let id = e.listed.id;
            if watched {
                if e.pos != e.last_move.0 {
                    e.last_move = (e.pos, self.tick as u32);
                }
                if e.last_move.1 != 0 && (self.tick as u32).wrapping_sub(e.last_move.1) < ROUND as u32 {
                    moved.push((id, e.pos, e.vel));
                }
            }
            if (self.tick as i64 + id as i64) % 10 == 0 && e.pos != e.kept_pos {
                e.kept_pos = e.pos;
                kept.push((id, e.pos, e.vel));
            }
        }
        if !moved.is_empty() {
            moved.sort_unstable_by_key(|m| m.0);
            self.broadcast_only(Some(Edition::Bedrock), Event::ThingsGo { list: moved, at: (self.tick % ROUND as u64) as u8 });
        }
        if !kept.is_empty() {
            kept.sort_unstable_by_key(|m| m.0);
            self.players.overhear(&Arc::new(Event::EntitiesMoved(kept)));
        }
    }

    /// `Entity.teleport` in its level: clients put it there at once (Java `TELEPORT_ENTITY`).
    pub(super) fn light_teleported(&mut self, id: i32) {
        let Some(e) = self.entities.get(&id) else { return };
        let (pos, vel, [yaw, pitch]) = (e.pos, e.vel, e.rot);
        let path = Path { put: Some(vel), ..Path::default() };
        let put = MobUpdate::Move { id, ty: e.ty(), from: pos, to: pos, pos: true, rot: true, sync: true, near: false, yaw, pitch, head_yaw: 0.0, on_ground: e.on_ground, path };
        self.broadcast(Event::LightUpdates(vec![put].into()));
        self.broadcast(Event::EntitiesMoved(vec![(id, pos, vel)]));
    }
}
