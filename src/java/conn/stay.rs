//! A client that goes to the Nether and back without a loading screen (`java/stay.rs`): it stays
//! in the level it has, and its land is exchanged at one go once there is land to stand on.
//!
//! A game with mods does go to the other dimension, as those tell them apart by their names. If the
//! companion mod is among them, it leaves the loading screen out when it is told to (`WALK_ON`).

use super::*;
use crate::java::stay::{self, Fit};

/// What the companion mod hears just before a respawn packet that is to bring no loading screen (`WalkOnPayload`).
/// Games without it discard it.
pub(super) const WALK_ON: &str = "flint:walk_on";

/// Whoever has no land to arrive on by then goes there all the same.
const LONGEST: std::time::Duration = std::time::Duration::from_secs(3);

/// A client between two dimensions: it still has the old one's land, and the server's side of it
/// is in the new one already.
pub(super) struct Crossing {
    old: Vec<ChunkPos>,
    /// Where it will be told it is (`teleport_by`).
    told: (Pos, u16),
    since: std::time::Instant,
}

impl Play {
    /// What the client takes its dimension for.
    pub(super) fn shown_dim(&self, d: Dim) -> Dim {
        if self.stays { stay::shown_as(d) } else { d }
    }

    /// Whether the client is somewhere else than it thinks.
    pub(super) fn is_fooled(&self) -> bool {
        self.shown_dim(self.dim) != self.dim
    }

    /// Whether to spare this client loading screens. Not one with mods: its maps, far land and
    /// shaders tell dimensions apart by their names. Older versions know no light in biomes.
    pub(super) fn may_stay(&self) -> bool {
        stay::wanted() && self.brand == "vanilla" && self.c.wr.older.is_none()
    }

    /// Whether the companion mod is to leave the loading screen out on this way.
    pub(super) fn may_walk_on(&self, from: Dim, c: &crate::game::DimChange) -> bool {
        stay::wanted() && self.c.wr.older.is_none() && c.why == crate::game::Crossing::Journey && stay::shown_as(from) == stay::shown_as(c.dim)
    }

    /// From here on chunks are told as the client's level has them.
    pub(super) fn fit_land(&mut self) {
        self.c.wr.fit = if self.stays { Fit::new(self.dim, self.shown_dim(self.dim)) } else { None };
    }

    /// The name by which the client knows a dimension that a place is in: in the Nether it has to
    /// take the Overworld for some other one, or its compass would point there.
    pub(super) fn told_name(&self, d: Dim) -> &'static str {
        if !self.is_fooled() {
            d.key()
        } else if d == self.dim {
            self.shown_dim(d).key()
        } else if d == self.shown_dim(self.dim) {
            self.dim.key()
        } else {
            d.key()
        }
    }

    /// All entities the client has, by the numbers it knows them by.
    pub(super) fn known_entities(&self) -> Vec<i32> {
        let mut all: Vec<i32> = self.entities.iter().copied().chain(self.mobs.iter().map(|&id| self.bodies.of(id))).chain(self.bodies.waiting()).chain(self.apart.ids()).chain(self.sparks.ids()).chain(self.drawings.ids()).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    pub(super) fn forget_entities(&mut self, mut gone: Vec<i32>) {
        let me = self.id;
        gone.retain(|&e| e != me);
        for part in gone.chunks(1024) {
            self.c.send(cb::REMOVE_ENTITIES, |b| {
                b.var(part.len() as i32);
                part.iter().for_each(|e| b.var(*e));
            });
        }
    }

    /// The land the client has, as its player goes elsewhere (what it had not left yet counts).
    pub(super) fn land_left(&mut self) -> Vec<ChunkPos> {
        let mut old: Vec<ChunkPos> = self.loaded.iter().copied().collect();
        old.extend(self.crossing.take().into_iter().flat_map(|c| c.old));
        old
    }

    /// Begin to cross: nothing the client says of where it is counts until it is there.
    pub(super) fn cross(&mut self, old: Vec<ChunkPos>, told: (Pos, u16)) {
        self.awaiting_tp = self.teleport_id + 1;
        self.crossing = Some(Crossing { old, told, since: std::time::Instant::now() });
    }

    /// The land around the player is ready, or has been waited for long enough.
    pub(super) fn can_land(&self) -> bool {
        let Some(c) = &self.crossing else { return true };
        let at = self.center;
        let around = (-1..=1).flat_map(|x| (-1..=1).map(move |z| ChunkPos { x: at.x + x, z: at.z + z }));
        // (All are asked for, not only those up to the first that is missing.)
        let missing = around.filter(|p| self.world.java_chunk_ready(*p).is_none()).count();
        missing == 0 || c.since.elapsed() > LONGEST
    }

    /// Runs after every turn of the connection's loop.
    pub(super) fn stay_turn(&mut self) {
        if self.crossing.as_ref().is_some_and(|c| c.since.elapsed() > LONGEST) {
            self.send_missing_chunks();
        }
    }

    /// Exchange the land: all of the new that is ready by now.
    pub(super) fn land(&mut self) {
        let Some(Crossing { old, told, .. }) = self.crossing.take() else { return };
        for p in old {
            self.c.send(cb::FORGET_LEVEL_CHUNK, |b| b.i64_be((p.x as u32 as i64) | ((p.z as u32 as i64) << 32)));
        }
        self.send_center();
        self.send_missing_chunks();
        self.teleport_by(told.0, told.1);
        // (A client says so itself only when its loading screen goes.)
        self.game.send(ToGame::Loaded { id: self.id });
    }

    /// A teleport while the client is still to arrive: it arrives there. False: not crossing.
    pub(super) fn crosses_to(&mut self, p: Pos, rel: u16) -> bool {
        let Some(c) = &mut self.crossing else { return false };
        if rel == 0 {
            c.told = (p, 0);
            return true;
        }
        self.land();
        false
    }
}
