//! Ender pearls and who threw them (vanilla `ThrownEnderpearl` and the pearl parts of
//! `ServerPlayer`): the thrower is brought to where the pearl lands from any dimension, a
//! pearl keeps the chunks it flies through going while its thrower is online, and it leaves
//! and comes back with them.

use super::commands::Ticket;
use super::travel::Trip;
use super::*;
use crate::game::mob::types_gen::id as ty;
use crate::game::mob::{self, Mob, projectile as pj};
use crate::nbt::Tag;
use crate::world::dim::Dim;

/// Who threw a pearl, wherever they are.
#[derive(Clone, Copy)]
struct Thrower {
    id: i32,
    dim: Dim,
    player: bool,
}

impl Sim {
    /// `ThrownEnderpearl.getOwner`: the thrower in any dimension.
    fn pearl_thrower(&mut self, m: &Mob) -> Option<Thrower> {
        let uuid = pj::proj(m)?.owner?;
        self.reach_player(uuid);
        if let Some(p) = self.players.within_reach().find(|p| p.snap.uuid == uuid) {
            return Some(Thrower { id: p.snap.id, dim: p.snap.dim, player: true });
        }
        let id = self.ent_by_uuid_anywhere(uuid)?;
        Some(Thrower { id, dim: self.ent_level(id)?, player: false })
    }

    /// `ThrownEnderpearl.tick` before the flight: a pearl whose player died vanishes (game
    /// rule), unless they left the End through the credits.
    pub(super) fn pearl_owner_alive(&self, m: &Mob) -> bool {
        let Some(uuid) = pj::proj(m).and_then(|p| p.owner) else { return true };
        self.dead_online(uuid) != Some(true) || !self.rules.bool("ender_pearls_vanish_on_death")
    }

    /// `ThrownEnderpearl.tick` after the flight: every 39 ticks, and whenever it comes into
    /// another chunk, a player's pearl renews the ticket of the chunks around it.
    pub(super) fn pearl_ticket(&mut self, m: &mut Mob, from: [f64; 3]) {
        if m.removed {
            return;
        }
        let chunk = |p: [f64; 3]| (p[0].floor() as i32 >> 4, p[2].floor() as i32 >> 4);
        let at = m.pos;
        let Some(p) = pj::proj_mut(m) else { return };
        p.ticket_timer -= 1;
        if p.ticket_timer > 0 && chunk(from) == chunk(at) {
            return;
        }
        let owner = p.owner;
        if owner.is_some_and(|u| self.dead_online(u).is_some()) {
            pj::proj_mut(m).unwrap().ticket_timer = Ticket::EnderPearl.timeout() as i32 - 1;
            self.place_ticket(Ticket::EnderPearl, at.map(|v| v.floor() as i32));
        }
    }

    /// `ThrownEnderpearl.onInsideBlock`: a pearl in an end gateway counts as its player
    /// going in (the Remote Getaway advancement).
    pub(super) fn pearl_in_gateway(&mut self, m: &Mob, state: u16) {
        let Some(uuid) = pj::proj(m).and_then(|p| p.owner) else { return };
        self.reach_player(uuid);
        if let Some(id) = self.players.within_reach().find(|p| p.snap.uuid == uuid).map(|p| p.snap.id) {
            self.adv_entered_block(id, state);
        }
    }

    /// `ThrownEnderpearl.onHit`: the thrower lands where the pearl was at the start of the
    /// tick, takes 5 damage, and may bring an endermite.
    pub(super) fn pearl_teleport(&mut self, m: &mut Mob) {
        let Some(o) = self.pearl_thrower(m) else { return };
        let (here, to) = (self.dim(), m.old_pos);
        self.enter(o.dim);
        let allowed = self.pearl_moves(o, here) && (!o.player || self.plugin_teleport(o.id, here, to, crate::plugin::TeleportCause::EnderPearl));
        self.enter(here);
        if !allowed {
            return;
        }
        let eyes = |s: &Sim| s.players.get(&o.id).map(|p| [p.snap.pos.x, p.snap.pos.y + 1.62, p.snap.pos.z]);
        let left = eyes(self);
        let cooling = m.portal.cooldown > 0;
        // (The pearl goes last: what the journey and the harm set off still finds it.)
        if !self.lend(m, |s| s.pearl_brings(o, to, cooling)) {
            return;
        }
        self.broadcast_near(to, 16.0, Event::Sound { java: "entity.player.teleport", bedrock: "", pos: to, volume: 1.0, pitch: 1.0 });
        // BDS 1.26.71: a sound where they were and one where they are, and the pearl's sparkles.
        let heard = [(2013, Some(m.pos)), (1032, left), (1032, Some([to[0], to[1] + 1.62, to[2]]))];
        for (id, at) in heard {
            if let Some(at) = at {
                self.broadcast_near(at, 64.0, Event::BedrockLevelEvent { pos: at.map(|v| v as f32), id, data: 0 });
            }
        }
    }

    /// The thrower lands at `to` in the active level. `cooling`: the pearl has just been through a portal.
    /// False when the player is not there any more.
    fn pearl_brings(&mut self, o: Thrower, to: [f64; 3], cooling: bool) -> bool {
        let here = self.dim();
        if o.player {
            let Some(p) = self.players.get(&o.id) else { return false };
            let at = p.snap.pos;
            if fastrand::f32() < 0.05 && self.s.difficulty > 0 && self.rules.bool("spawn_monsters") {
                if let Some(mite) = mob::types::by_name("endermite") {
                    self.spawn_mob(mite, [at.x, at.y, at.z], mob::SpawnReason::Triggered, Some(at.yaw));
                }
            }
            if cooling
                && let Some(p) = self.players.get_mut(&o.id)
            {
                p.portal.cooldown = super::portal::PLAYER_COOLDOWN;
            }
            self.enter(o.dim);
            self.travel(o.id, &Trip::to(here, to, None), false);
            self.enter(here);
            if let Some(p) = self.players.get_mut(&o.id) {
                p.end_fall();
                (p.impulse_at, p.impulse_grace) = (None, 0);
            }
            self.hurt(o.id, 5.0, DamageKind::EnderPearl, None, 0.0);
        } else {
            self.enter(o.dim);
            let rot = self.mobs.list.get(&o.id).map(|e| [e.yaw, e.pitch]);
            let new = self.travel(o.id, &Trip::to(here, to, rot), false);
            self.enter(here);
            if let Some(e) = new.and_then(|n| self.mobs.list.get_mut(&n)) {
                e.fall_distance = 0.0;
            }
        }
        true
    }

    /// `isAllowedToTeleportOwner` (the active level is the thrower's).
    fn pearl_moves(&self, o: Thrower, to: Dim) -> bool {
        if o.player {
            return self.players.get(&o.id).is_some_and(|p| !p.dead && !p.portal.won_game && p.sleep.bed.is_none());
        }
        self.mobs.list.get(&o.id).is_some_and(|e| if o.dim == to { e.alive() && !e.removed && !mob::sleep::sleeping(e) } else { mob::portal::can_use(e, true) })
    }

    /// `ServerPlayer.saveEnderPearls`: a player's pearls in the air of this level, as saved.
    pub(super) fn pearls_saved(&self, owner: uuid::Uuid) -> Vec<(i32, Tag)> {
        let mine = self.mobs.list.of_kind(ty::ENDER_PEARL).filter(|m| pj::proj(m).is_some_and(|p| p.owner == Some(owner)));
        let saved = mine.filter_map(|m| {
            let mut c = self.save_with_passengers(m.id)?;
            c.insert("ender_pearl_dimension", Tag::String(self.dim().key().into()));
            Some((m.id, Tag::Compound(c)))
        });
        saved.collect()
    }

    /// `PlayerList.remove`: a leaving player's pearls in the air go with them (saved as
    /// `ender_pearls` with the player).
    pub(super) fn leave_pearls_on_quit(&mut self, id: i32) {
        let Some(uuid) = self.players.get(&id).map(|p| p.snap.uuid) else { return };
        let mut list = Vec::new();
        self.each_level(|s| {
            for (id, c) in s.pearls_saved(uuid) {
                list.push(c);
                s.remove_with_passengers(id);
            }
        });
        if let Some(p) = self.players.get_mut(&id) {
            p.pearls = list;
        }
    }

    /// `ServerPlayer.loadAndSpawnEnderPearls`: a joining player's pearls fly on.
    pub(super) fn restore_pearls(&mut self, list: &[Tag]) {
        let back = self.dim();
        for c in list.iter().filter_map(Tag::as_compound) {
            let Some(dim) = c.str("ender_pearl_dimension").and_then(Dim::from_key) else { continue };
            self.enter(dim);
            if let Some(at) = self.load_with_passengers(c).and_then(|id| self.mobs.list.get(&id)).map(|m| m.pos) {
                self.place_ticket(Ticket::EnderPearl, at.map(|v| v.floor() as i32));
            } else {
                log::warn!("Failed to spawn player ender pearl in level ({}), skipping", dim.key());
            }
        }
        self.enter(back);
    }

    /// Where a pearl's trip through a portal ends, it is loaded for a while whatever the
    /// portal does (`ThrownEnderpearl.teleport`).
    pub(super) fn pearl_arrived(&mut self, kind: u16, at: [f64; 3]) {
        if kind == ty::ENDER_PEARL {
            self.place_ticket(Ticket::Portal, at.map(|v| v.floor() as i32));
        }
    }
}
