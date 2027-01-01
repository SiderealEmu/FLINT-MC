//! Which other players each player is shown (vanilla `ChunkMap.TrackedEntity` for players): those
//! within the tracking range of players (32 chunks), but never past the player's own view, and
//! no spectators, whom only other spectators see. Everyone is on the player list wherever they
//! are; only the bodies come and go.
//!
//! A connection is told of a body with `Event::PlayerShown` and loses it with
//! `Event::PlayersHidden`. What happens to players still goes out to the whole level, and each
//! connection passes on what is about a body it has.

use super::plugin_disguises::bodies_gone;
use crate::plugin::player_moves::Playing;
use super::*;
use std::borrow::Cow;

/// What decides who sees a player and whom that player sees.
#[derive(Clone, PartialEq)]
struct Eye {
    id: i32,
    /// Where the player is (x, z): height does not count.
    at: [f64; 2],
    /// How far the player sees others, squared, in blocks.
    range: f64,
    spectator: bool,
    /// Nobody sees them: a spectator looking through something else's eyes, or a player whose
    /// dead body has vanished.
    away: bool,
    /// Those a plugin hides from the player (`Player::cannot_see`), or keeps out of their view
    /// (`Player::out_of_view_of`).
    cannot_see: Vec<i32>,
}

/// Who saw whom when it was last settled, for the level's players in id order: a row of bits
/// for each of them, one for each player they see. The same as every player's `sees`, in a form
/// that a thousand players' thousand looks a tick go through quickly.
#[derive(Default)]
pub(super) struct Sight {
    eyes: Vec<Eye>,
    rows: Vec<u64>,
}

/// `Sight` for asking.
pub(super) struct Bodies<'a> {
    rows: Cow<'a, [u64]>,
    words: usize,
    place: rustc_hash::FxHashMap<i32, usize>,
    /// Who to ask while there are no rows.
    players: Option<&'a Players>,
}

/// A player as `Bodies` knows them.
#[derive(Clone, Copy)]
pub(super) struct Placed(i32, Option<usize>);

impl Bodies<'_> {
    /// Made up: a row of bits for each of `ids`, in id order.
    #[cfg(test)]
    pub fn of(ids: &[i32], rows: Vec<u64>) -> Bodies<'static> {
        Bodies { rows: rows.into(), words: ids.len().div_ceil(64), place: ids.iter().enumerate().map(|(i, &id)| (id, i)).collect(), players: None }
    }

    /// To be asked later on, whatever comes of the players (`None`: the players have to be asked).
    pub fn kept(self) -> Option<Bodies<'static>> {
        self.players.is_none().then(|| Bodies { rows: Cow::Owned(self.rows.into_owned()), words: self.words, place: self.place, players: None })
    }

    /// Looked up once for many questions.
    pub fn find(&self, id: i32) -> Placed {
        Placed(id, self.place.get(&id).copied())
    }

    /// Whether the viewer's client has the other's body.
    #[inline]
    pub fn has(&self, viewer: Placed, other: Placed) -> bool {
        match (viewer.1, other.1) {
            (Some(v), Some(i)) => self.rows[v * self.words + i / 64] >> (i % 64) & 1 != 0,
            _ => self.players.and_then(|p| p.get_near(&viewer.0)).is_some_and(|p| p.sees.binary_search(&other.0).is_ok()),
        }
    }
}

/// Which of up to 64 players are within range of `eye`, as bits.
#[inline]
fn near(eye: &Eye, xs: &[f64], zs: &[f64]) -> u64 {
    let mut hits = [0u8; 64];
    for ((hit, x), z) in hits.iter_mut().zip(xs).zip(zs) {
        let (dx, dz) = (x - eye.at[0], z - eye.at[1]);
        *hit = (dx * dx + dz * dz <= eye.range) as u8;
    }
    // Eight bytes of 0 or 1 at a time: the product has them side by side in its top byte.
    let packed = |b: &[u8]| u64::from_le_bytes(b.try_into().unwrap()).wrapping_mul(0x0102_0408_1020_4080) >> 56;
    hits.chunks_exact(8).enumerate().fold(0, |m, (i, b)| m | packed(b) << (i * 8))
}

impl Sim {
    /// The active level's players, in id order.
    fn eyes(&self) -> Vec<Eye> {
        let mut eyes: Vec<Eye> = self
            .watchers()
            .into_iter()
            .map(|w| {
                let p = &self.players[&w.id];
                Eye {
                    id: w.id,
                    at: [w.pos[0], w.pos[2]],
                    range: w.reach(mobs::PLAYER_TRACKING).powi(2),
                    spectator: p.gamemode == 3,
                    away: self.knows().is_none() && self.cmd.cameras.contains_key(&w.id) || p.body_gone(),
                    cannot_see: p.cannot_see.clone(),
                }
            })
            .collect();
        eyes.sort_unstable_by_key(|e| e.id);
        for i in 0..eyes.len() {
            let p = &self.players[&eyes[i].id];
            if p.out_of_view_of.is_empty() {
                continue;
            }
            for eye in eyes.iter_mut().filter(|e| p.out_of_view_of.binary_search(&self.players[&e.id].snap.uuid).is_ok()) {
                eye.cannot_see.push(p.snap.id);
            }
        }
        eyes
    }

    /// Show and hide the active level's players to each other, now that they are where they are
    /// (`TrackedEntity.updatePlayer`, `ServerPlayer.broadcastToPlayer`).
    pub(super) fn track_players(&mut self) {
        let eyes = self.eyes();
        if eyes == self.mobs.sight.eyes {
            return;
        }
        let words = eyes.len().div_ceil(64);
        let mut last = std::mem::take(&mut self.mobs.sight);
        if !last.eyes.iter().map(|e| e.id).eq(eyes.iter().map(|e| e.id)) {
            // Others are here than last time: the rows anew, without those who left.
            last.rows = vec![0; words * eyes.len()];
            for (eye, row) in eyes.iter().zip(last.rows.chunks_exact_mut(words.max(1))) {
                let Some(p) = self.players.get_mut_aside(&eye.id) else { continue };
                let mut left = Vec::new();
                p.sees.retain(|&id| match eyes.binary_search_by_key(&id, |e| e.id) {
                    Ok(i) => {
                        row[i / 64] |= 1 << (i % 64);
                        true
                    }
                    Err(_) => {
                        left.push(id);
                        false
                    }
                });
                if !left.is_empty() {
                    bodies_gone(p, left, &self.plugins.disguises);
                }
            }
        }
        let (xs, zs): (Vec<f64>, Vec<f64>) = eyes.iter().map(|e| (e.at[0], e.at[1])).unzip();
        // Who can be seen at all: by other spectators, and by everyone.
        let mask = |f: fn(&Eye) -> bool| -> Vec<u64> { eyes.chunks(64).map(|c| c.iter().enumerate().fold(0, |m, (i, e)| m | (f(e) as u64) << i)).collect() };
        let (there, plain) = (mask(|e| !e.away), mask(|e| !e.away && !e.spectator));
        let mut shown: Vec<(i32, i32)> = Vec::new();
        for (n, (eye, row)) in eyes.iter().zip(last.rows.chunks_exact_mut(words.max(1))).enumerate() {
            let (mut new, mut gone) = (Vec::new(), Vec::new());
            for (w, had) in row.iter_mut().enumerate() {
                let part = w * 64..eyes.len().min(w * 64 + 64);
                let mut sees = near(eye, &xs[part.clone()], &zs[part]) & if eye.spectator { there[w] } else { plain[w] };
                if w == n / 64 {
                    sees &= !(1 << (n % 64));
                }
                for i in eye.cannot_see.iter().filter_map(|id| eyes.binary_search_by_key(id, |e| e.id).ok()).filter(|i| i / 64 == w) {
                    sees &= !(1 << (i % 64));
                }
                let mut changed = std::mem::replace(had, sees) ^ sees;
                while changed != 0 {
                    let i = changed.trailing_zeros();
                    changed &= changed - 1;
                    let id = eyes[w * 64 + i as usize].id;
                    if sees >> i & 1 != 0 { new.push(id) } else { gone.push(id) }
                }
            }
            if new.is_empty() && gone.is_empty() {
                continue;
            }
            let Some(p) = self.players.get_mut_aside(&eye.id) else { continue };
            p.sees.retain(|id| gone.binary_search(id).is_err());
            p.sees.extend(&new);
            p.sees.sort_unstable();
            if !gone.is_empty() {
                bodies_gone(p, gone, &self.plugins.disguises);
            }
            shown.extend(new.into_iter().map(|id| (eye.id, id)));
        }
        self.mobs.sight = Sight { eyes, rows: last.rows };
        for (viewer, id) in shown {
            let costume = self.plugins.disguises.get(&id);
            if costume.is_some_and(|c| self.players.get(&viewer).is_some_and(|p| c.is_for(p))) {
                self.show_disguise(viewer, id);
            } else {
                self.show_body(viewer, id);
            }
        }
    }

    /// Whose client has whose body, for asking about everyone at once.
    pub(super) fn bodies(&self) -> Bodies<'_> {
        let Sight { eyes, rows } = &self.mobs.sight;
        Bodies {
            rows: rows.into(),
            words: eyes.len().div_ceil(64),
            place: eyes.iter().enumerate().map(|(i, e)| (e.id, i)).collect(),
            // (Right after a level was put together from its areas nobody has made one yet.)
            players: eyes.is_empty().then_some(&self.players),
        }
    }

    /// A player's body for someone who did not have it, with what it is doing.
    fn show_body(&self, viewer: i32, id: i32) {
        let Some(to) = self.players.get(&viewer) else { return };
        self.body_events(id).into_iter().for_each(|ev| to.send(ev));
    }

    /// What somebody is told of a player's body who did not have it.
    pub(super) fn body_events(&self, id: i32) -> Vec<Event> {
        let Some(p) = self.players.get(&id) else { return Vec::new() };
        let mut out = vec![Event::PlayerShown(p.snap.clone(), p.told_at())];
        if let Some(u) = &p.using {
            out.push(Event::Using { id, hand: Some(u.hand) });
        }
        if self.eng.spins.contains_key(&id) {
            out.push(Event::SpinAttack { id, on: true });
        }
        if let Some(&Playing { play, .. }) = self.plugins.playing.get(&id) {
            out.push(Event::PlayerMove {
                id,
                play: Some(play),
            });
        }
        if self.mobs.solids.feet.get(&id).is_some_and(|f| f.stands_still()) {
            out.push(Event::StandsAboard { id, on: true });
        }
        if let Some(bed) = p.sleep.bed {
            out.push(Event::Sleeping { id, bed: Some(bed) });
        }
        // `ServerEntity.sendPairingData`: who sits on the vehicle, in case the viewer had it first.
        if let Some(v) = p.vehicle {
            let u = mob::track::MobUpdate::Passengers { id: v, list: self.passengers_shown(v), seats: self.seat_offsets(v) };
            out.push(Event::MobUpdates(vec![u].into()));
        }
        out
    }

    /// Take a player's body away from everyone who has it: it left the level, or is about to
    /// come back as a new one (`PlayerList.respawn`). `track_players` shows it again.
    pub(super) fn take_body(&mut self, id: i32) {
        self.take_body_from(id, |_| true);
    }

    /// The same, from some of them.
    pub(super) fn take_body_from(&mut self, id: i32, whom: impl Fn(&Player) -> bool) {
        for p in self.players.values_mut().filter(|p| whom(p)) {
            if let Ok(i) = p.sees.binary_search(&id) {
                p.sees.remove(i);
                bodies_gone(p, vec![id], &self.plugins.disguises);
            }
        }
        if let Some(c) = self.plugins.disguises.get_mut(&id) {
            c.put_off();
        }
        self.mobs.sight = Default::default();
    }

    /// A second after dying a Java player is taken out of the world (`tickDeath`,
    /// `ChunkMap.removeEntity`): the others lose the body, and the player, behind the death
    /// screen, loses everyone and everything else until the respawn. (Bedrock players keep
    /// seeing the world.)
    pub(super) fn body_vanishes(&mut self, id: i32) {
        self.take_body(id);
        let Some(p) = self.players.get_mut(&id).filter(|p| p.unseeing()) else { return };
        let players = std::mem::take(&mut p.sees);
        bodies_gone(p, players, &self.plugins.disguises);
        let mobs = self.mobs.seen.remove(&id).unwrap_or_default();
        let things = self.mobs.seen_entities.remove(&id).unwrap_or_default();
        self.hide_mobs(id, mobs);
        self.players[&id].send(Event::EntitiesRemoved(things));
    }
}
