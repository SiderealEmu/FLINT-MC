//! Parrots on players' shoulders (vanilla `ShoulderRidingEntity` and the shoulder parts of
//! `ServerPlayer`): a tamed parrot that touches its owner lands on a free shoulder and leaves
//! the world, saved inside the player. It chatters now and then, and hops off when the
//! player falls, touches water or powder snow, flies, gets hurt, dies or turns spectator.

use super::Sim;
use crate::game::mob::kinds::parrot;
use crate::game::mob::{self, types_gen::id as ty};
use crate::game::{Event, Shoulder};
use crate::nbt::{Compound, Tag};

/// Vanilla `SoundSource.PLAYERS`.
const PLAYERS: u8 = 7;

/// `ServerPlayer.extractParrotVariant`: the variant of a saved parrot (None for anything else).
fn shoulder_variant(tag: &Compound) -> Option<u8> {
    if tag.str("id") != Some("minecraft:parrot") {
        return None;
    }
    Some(tag.int("Variant").unwrap_or(0).clamp(0, 4) as u8)
}

impl Sim {
    /// What viewers see of a player's shoulders: the variants, each with a Bedrock actor id
    /// (kept while the same parrot stays, a new one for a new parrot).
    pub(super) fn shoulder_state(&mut self, tags: &[Compound; 2], old: [Option<Shoulder>; 2]) -> [Option<Shoulder>; 2] {
        let mut out = [None; 2];
        for i in 0..2 {
            if let Some(variant) = shoulder_variant(&tags[i]) {
                let actor = match old[i] {
                    Some(s) => s.actor,
                    None => self.alloc_id(),
                };
                out[i] = Some(Shoulder { variant, actor });
            }
        }
        out
    }

    /// Tell everyone when a player's shoulders changed.
    fn sync_shoulders(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let (tags, old) = (p.shoulder.clone(), p.snap.shoulders);
        let new = self.shoulder_state(&tags, old);
        if new != old {
            if let Some(p) = self.players.get_mut(&id) {
                p.snap.shoulders = new;
            }
            self.broadcast(Event::Shoulders { id, shoulders: new });
        }
    }

    /// `ShoulderRidingEntity.setEntityOnShoulder` and `ServerPlayer.setEntityOnShoulder`: the
    /// parrot lands on the first free shoulder of a player standing on the ground, out of
    /// water and powder snow (players never ride anything yet).
    pub(super) fn land_on_shoulder(&mut self, player: i32, parrot: i32) {
        let Some(m) = self.mobs.list.get(&parrot) else { return };
        if m.removed || !m.alive() {
            return;
        }
        let Some(p) = self.players.get(&player) else { return };
        if p.dead || !p.snap.pos.on_ground || p.env.in_water || p.env.in_powder_snow {
            return;
        }
        let Some(side) = p.shoulder.iter().position(|c| c.0.is_empty()) else { return };
        let tag = mob::save::save(m);
        let now = self.world.game_time();
        if let Some(m) = self.mobs.list.get_mut(&parrot) {
            m.removed = true;
        }
        if let Some(p) = self.players.get_mut(&player) {
            p.shoulder[side] = tag;
            p.shoulder_since = now;
        }
        self.sync_shoulders(player);
    }

    /// `ServerPlayer.handleShoulderEntities`, once a tick.
    pub(super) fn player_shoulders(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        if p.dead || p.shoulder.iter().all(|c| c.0.is_empty()) {
            return;
        }
        for side in 0..2 {
            self.shoulder_chatter(id, side);
        }
        let Some(p) = self.players.get(&id) else { return };
        // (Sleeping would count too: players don't sleep in Flint yet.)
        if p.fall_distance > 0.5 || p.env.in_water || p.is_flying() || p.env.in_powder_snow {
            self.drop_shoulder_parrots(id);
        }
    }

    /// `playShoulderEntityAmbientSound`: one tick in 200, a parrot that isn't silent imitates
    /// a mob nearby or makes its own sound.
    fn shoulder_chatter(&mut self, id: i32, side: usize) {
        let Some(p) = self.players.get(&id) else { return };
        let tag = &p.shoulder[side];
        if tag.0.is_empty() || tag.int("Silent").unwrap_or(0) != 0 || fastrand::i32(0..200) != 0 {
            return;
        }
        if shoulder_variant(tag).is_none() {
            return;
        }
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        if self.imitate_near_player(id, pos) {
            return;
        }
        let (java, bedrock) = parrot::ambient_sound(self.s.difficulty == 0, |n| fastrand::i32(0..n));
        let pitch = (fastrand::f32() - fastrand::f32()) * 0.2 + 1.0;
        self.broadcast(Event::MobSound { java, bedrock, pos, volume: 1.0, pitch, source: PLAYERS, entity: mob::types::get(ty::PARROT).bedrock, baby: false, block: 0 });
    }

    /// `Parrot.imitateNearbyMobs` for a player: half the time, one of the mobs a parrot can
    /// imitate within 20 blocks (a silent one keeps the parrot quiet).
    fn imitate_near_player(&mut self, id: i32, pos: [f64; 3]) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        if p.dead || fastrand::i32(0..2) != 0 {
            return false;
        }
        let area = crate::game::physics::Aabb::at(pos, super::PLAYER_WIDTH, super::PLAYER_HEIGHT).inflate(20.0, 20.0, 20.0);
        let near: Vec<(u16, bool)> =
            self.mobs.list.values().filter(|m| !m.removed && parrot::imitation(m.ty).is_some() && m.bb().intersects(&area)).map(|m| (m.ty, m.silent)).collect();
        if near.is_empty() {
            return false;
        }
        let (t, silent) = near[fastrand::usize(0..near.len())];
        if silent {
            return false;
        }
        let Some((java, bedrock)) = parrot::imitation(t) else { return false };
        let pitch = (fastrand::f32() - fastrand::f32()) * 0.2 + 1.0;
        self.broadcast(Event::MobSound { java, bedrock, pos, volume: 0.7, pitch, source: PLAYERS, entity: mob::types::get(ty::PARROT).bedrock, baby: false, block: 0 });
        true
    }

    /// `ServerPlayer.removeEntitiesOnShoulder`: more than a second after the last landing,
    /// the parrots come back into the world just above the player, owned by them (in the
    /// player's dimension, whichever level is active).
    pub(super) fn drop_shoulder_parrots(&mut self, id: i32) {
        let Some(dim) = self.players.get(&id).filter(|p| p.shoulder.iter().any(|c| !c.0.is_empty())).map(|p| p.snap.dim) else { return };
        let back = self.dim();
        self.enter(dim);
        self.drop_shoulder_parrots_here(id);
        self.enter(back);
    }

    fn drop_shoulder_parrots_here(&mut self, id: i32) {
        let now = self.world.game_time();
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.shoulder.iter().all(|c| c.0.is_empty()) || p.shoulder_since + 20 >= now {
            return;
        }
        let tags = std::mem::take(&mut p.shoulder);
        let (pos, owner) = ([p.snap.pos.x, p.snap.pos.y + 0.7f32 as f64, p.snap.pos.z], p.snap.uuid);
        for mut tag in tags {
            if tag.0.is_empty() {
                continue;
            }
            tag.insert("Pos", Tag::List(6, pos.iter().map(|&v| Tag::Double(v)).collect()));
            let eid = self.alloc_id();
            let Some(mut m) = mob::save::load(&tag, eid) else { continue };
            // `addWithUUID` refuses an entity whose UUID is already in the world.
            if self.mobs.list.values().any(|o| o.uuid == m.uuid && !o.removed) {
                continue;
            }
            if m.t.is_a(mob::types_gen::base::TAMABLEANIMAL) {
                m.set_owner(Some(owner));
            }
            self.add_mob(m);
        }
        self.sync_shoulders(id);
    }
}
