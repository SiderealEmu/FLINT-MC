//! Land that is not there yet.
//!
//! Vanilla's server stands still while it makes a chunk that something needs at once: after
//! `/tp` to far away, on the far side of a new portal, at the end gateway's exit. Here only
//! whoever needs the land waits, and everyone else goes on:
//!
//! - A player whose surroundings are missing stands still: what their client says waits in
//!   the mail, and they have no turns of their own, until the land is there. To them it is
//!   what they would have had on vanilla, where the whole server waits with them.
//! - Whoever joins or respawns does so when the place they will be at has been found and is
//!   there (vanilla `PrepareSpawnTask`, `PlayerSpawnFinder`).
//! - What goes through a portal has no turn until the far side is there.
//!
//! Everything else only ticks in chunks that have their neighbours (`World::surrounded`), so
//! it does not come to the end of the land. Commands and functions still wait for the chunks
//! they need, as in vanilla: what comes after them counts on it.

use super::bed::{Respawn, Spawn};
use super::portal::END_SPAWN;
use super::update::P;
use super::*;
use crate::game::mob::{self, Mob};
use crate::game::player::PortalKind;
use crate::nbt::Compound;
use crate::world::SpawnPoint;
use crate::world::deeds::on_behalf;
use crate::world::dim::Dim;
use crate::world::ready::{near_column, without_waiting};
use crate::world::view::Viewer;
use std::collections::VecDeque;
use std::ops::Range;

/// How many blocks around a player the land must be there: further than anything they do in a
/// tick reaches.
const REACH: i32 = 8;
/// A client that says more than this while it waits is heard at once, at the price of waiting.
const MOST_MAIL: usize = 4096;
/// A move further than this is refused anyway (`player_moves.rs`): nothing is made for it.
const FAR_MOVE: f64 = 64.0;

/// The land around players is looked after in this many turns, and a player is part of one of them.
const TURNS: u64 = 20;

/// Whose land is looked after when: everybody's every five seconds (`Sim::keep_land`), but not that of all at the
/// same moment. With many on their way that took all cores for a quarter of a second, and the tick waited.
pub(super) struct Turns {
    since: std::time::Instant,
    /// So many turns are over.
    done: u64,
}

impl Turns {
    /// So much time is between two of them.
    pub const EVERY: std::time::Duration = std::time::Duration::from_millis(5000 / TURNS);

    pub fn begin() -> Turns {
        Turns { since: std::time::Instant::now(), done: 0 }
    }

    /// Those that are due, late ones too. (Nobody has two of them at once.)
    pub fn due(&mut self) -> Range<u64> {
        self.due_after(self.since.elapsed())
    }

    pub fn due_after(&mut self, time: std::time::Duration) -> Range<u64> {
        let now = (time.as_millis() / Turns::EVERY.as_millis()) as u64 + 1;
        std::mem::replace(&mut self.done, now).max(now.saturating_sub(TURNS))..now
    }

    /// Whether everything that has no turn of its own is due with these.
    pub fn whole(due: &Range<u64>) -> bool {
        due.clone().any(|t| t % TURNS == 0)
    }

    pub fn of(id: i32, due: &Range<u64>) -> bool {
        due.clone().any(|t| t % TURNS == id.rem_euclid(TURNS as i32) as u64)
    }
}

/// Who waits for land.
#[derive(Default)]
pub(super) struct Waiting {
    /// What players' clients said since their players stand still, by player.
    mail: HashMap<i32, VecDeque<ToGame>>,
    /// Those who want to join (`ToGame::Join`).
    joins: Vec<ToGame>,
    /// Decides where the next search for a place around the world spawn starts. It stays while
    /// a search is tried again, so that it goes on where it was.
    dice: std::cell::Cell<Option<i64>>,
    /// A world spawn with nothing safe right around it, and the nearest safe place, if any
    /// (`Sim::find_spawn`).
    refuge: std::cell::Cell<Option<(Dim, P, Option<P>)>>,
    /// The chunks that were there in this tick, from one to another corner: players stand together, and each is
    /// asked for several times.
    there: std::cell::RefCell<(u64, rustc_hash::FxHashSet<(Dim, [i32; 4])>)>,
    /// The land each player needs for the world around them to run, whatever their client is
    /// shown of it.
    views: HashMap<i32, Viewer>,
    /// Tests that are not about this: the whole game waits for land, as in vanilla.
    #[cfg(test)]
    pub all_wait: bool,
    /// What ticks is looked up in every tick, not every second: putting a level together does that
    /// too, and is not to make a difference.
    #[cfg(test)]
    pub looks_up_at_once: bool,
}

impl Waiting {
    /// Somebody waits to join (the game must tick for that, also with nobody online).
    pub fn at_the_door(&self) -> bool {
        !self.joins.is_empty()
    }

    /// A player is gone.
    pub fn forget(&mut self, id: i32) {
        self.mail.remove(&id);
        self.views.remove(&id);
    }

    /// What a player's client said since they stand still.
    pub fn mail_of(&mut self, id: i32) -> Vec<ToGame> {
        self.mail.remove(&id).map(Vec::from).unwrap_or_default()
    }

    /// Players come from another machine, where this was still to be done.
    pub fn take_mail(&mut self, id: i32, mail: Vec<ToGame>) {
        if !mail.is_empty() {
            self.mail.insert(id, mail.into());
        }
    }

    /// Who wants to join in this land is sent to the machine that has it.
    pub fn send_elsewhere(&mut self, to: u32, there: impl Fn(Dim, i32, i32) -> bool, spawn: SpawnPoint) {
        for j in std::mem::take(&mut self.joins) {
            let ToGame::Join { saved, .. } = &j else { continue };
            let guest = is_guest(&j);
            let goes = match saved.as_ref().and_then(saved_place) {
                Some((d, [x, z])) => there(d, block(x), block(z)),
                // (Somewhere around the spawn.)
                None => (-2..=2).any(|i| (-2..=2).any(|k| there(spawn.dim, spawn.pos[0] + i * 16, spawn.pos[2] + k * 16))),
            };
            match j {
                ToGame::Join { reply, .. } if goes && !guest => _ = reply.send(Err(crate::game::Refusal::Elsewhere(to))),
                j => self.joins.push(j),
            }
        }
    }

    /// Where those want to come in who share a connection with somebody.
    pub fn guests_at(&self, spawn: SpawnPoint) -> Vec<(Dim, (i32, i32))> {
        let at = |j: &ToGame| match j {
            ToGame::Join { saved, .. } => saved.as_ref().and_then(saved_place).map_or((spawn.dim, (spawn.pos[0] >> 4, spawn.pos[2] >> 4)), |(d, [x, z])| (d, (block(x) >> 4, block(z) >> 4))),
            _ => unreachable!("only who joins waits here"),
        };
        self.joins.iter().filter(|j| is_guest(j)).map(at).collect()
    }

    /// The server stops or makes way for its next version: nobody is let in any more.
    pub fn send_away(&mut self, why: &str) {
        self.mail.clear();
        for j in self.joins.drain(..) {
            if let ToGame::Join { reply, .. } = j {
                let _ = reply.send(Err(why.into()));
            }
        }
    }

    pub fn dice(&self) -> i64 {
        let n = self.dice.get().unwrap_or_else(|| fastrand::i64(0..i64::MAX));
        self.dice.set(Some(n));
        n
    }

    /// The search is over: the next one starts elsewhere.
    pub fn roll_dice(&mut self) {
        self.dice.set(None);
    }

    /// The nearest safe place that was found for a world spawn, if one was looked for.
    pub fn refuge(&self, d: Dim, spawn: P) -> Option<Option<P>> {
        self.refuge.get().filter(|(at, p, _)| (*at, *p) == (d, spawn)).map(|(.., found)| found)
    }

    pub fn set_refuge(&self, d: Dim, spawn: P, found: Option<P>) {
        self.refuge.set(Some((d, spawn, found)));
    }

    /// Nobody in particular waits for land, everything does.
    #[inline]
    pub fn all_wait(&self) -> bool {
        #[cfg(test)]
        return self.all_wait;
        #[cfg(not(test))]
        false
    }
}

/// The block a coordinate is in, within what a world can have.
fn block(v: f64) -> i32 {
    v.floor().clamp(-30_000_100.0, 30_000_100.0) as i32
}

impl Sim {
    /// Whether the land around a place is there. It is on its way otherwise.
    pub(super) fn land_there(&self, d: Dim, x: f64, z: f64) -> bool {
        let (x, z) = (block(x), block(z));
        let these = (d, [(x - REACH) >> 4, (z - REACH) >> 4, (x + REACH) >> 4, (z + REACH) >> 4]);
        let mut known = self.land.there.borrow_mut();
        if known.0 != self.tick {
            known.0 = self.tick;
            known.1.clear();
        }
        if known.1.contains(&these) {
            return true;
        }
        let there = self.worlds.get(d).ready(near_column(x, z, REACH));
        // (Chunks somebody has just asked for stay for much longer than a tick.)
        if there {
            known.1.insert(these);
        }
        there
    }

    /// Whether things in a chunk of the active level move: its neighbours are there.
    #[inline]
    pub(super) fn surrounded(&self, c: ChunkPos) -> bool {
        self.land.all_wait() || self.world.surrounded(c)
    }

    /// Whether a player has land around them, and is not on their way through a portal.
    pub(super) fn has_land(&self, id: i32) -> bool {
        self.land.all_wait() || self.players.get(&id).is_none_or(|p| p.portal.trip.is_none() && self.land_there(p.snap.dim, p.snap.pos.x, p.snap.pos.z))
    }

    // ---------- what clients say ----------

    /// Whether what a player's client says can be done now.
    fn may_do(&mut self, id: i32, msg: &ToGame) -> bool {
        if !self.has_land(id) {
            return false;
        }
        let Some(p) = self.players.get(&id) else { return true };
        let (d, at) = (p.snap.dim, p.snap.pos);
        let [x, z] = match msg {
            ToGame::Respawn { .. } => return !(p.dead || p.portal.won_game) || self.respawn_ready(id),
            ToGame::Move { pos, .. } => [pos.x, pos.z],
            ToGame::MoveVehicle { pos, .. } => [pos[0], pos[2]],
            _ => return true,
        };
        !((x - at.x).abs() <= FAR_MOVE && (z - at.z).abs() <= FAR_MOVE) || self.land_there(d, x, z)
    }

    /// The message, if it can be handled now. If not, it waits for the land it needs.
    pub(super) fn hold_back(&mut self, msg: ToGame) -> Option<ToGame> {
        if matches!(msg, ToGame::Join { .. }) {
            // (The lead has to know first that they stay here.)
            if !(self.s.seat.is_some() && is_guest(&msg)) && self.join_ready(&msg) {
                return Some(msg);
            }
            let guest = is_guest(&msg);
            self.land.joins.push(msg);
            if guest {
                self.guest_comes();
            }
            return None;
        }
        let Some(id) = msg.player() else { return Some(msg) };
        if self.s.seat.is_some() {
            match msg {
                ToGame::Stands { .. } | ToGame::Together { .. } => return Some(msg),
                ToGame::Arriving { on, .. } => self.is_coming(id, on),
                _ => {}
            }
        }
        if let Some(mail) = self.land.mail.get_mut(&id) {
            mail.push_back(msg);
            if mail.len() > MOST_MAIL {
                self.read_mail(id, true);
            }
            return None;
        }
        if self.may_do(id, &msg) {
            return Some(msg);
        }
        self.land.mail.insert(id, VecDeque::from([msg]));
        None
    }

    /// Before a tick: those whose land is there now join, and do what they wanted to.
    pub(super) fn let_through(&mut self) {
        self.let_in();
        if !self.land.mail.is_empty() {
            let mut ids: Vec<i32> = self.land.mail.keys().copied().collect();
            ids.sort_unstable();
            for id in ids {
                self.read_mail(id, false);
            }
        }
    }

    /// Those whose land is there now join. (Also between ticks: nobody has to wait for the next
    /// one.) Whether anybody did.
    pub(super) fn let_in(&mut self) -> bool {
        let mut any = false;
        for msg in std::mem::take(&mut self.land.joins) {
            if self.join_ready(&msg) {
                self.handle(msg);
                any = true;
            } else {
                self.land.joins.push(msg);
            }
        }
        any
    }

    /// Do what a player's client said while the player stood still. `now`: whatever it takes.
    fn read_mail(&mut self, id: i32, now: bool) {
        let Some(mut mail) = self.land.mail.remove(&id) else { return };
        while let Some(msg) = mail.pop_front() {
            if !now && !self.may_do(id, &msg) {
                mail.push_front(msg);
                self.land.mail.insert(id, mail);
                return;
            }
            self.handle(msg);
        }
    }

    // ---------- joining and respawning ----------

    /// Whether the place a player joins at is known and there.
    fn join_ready(&mut self, msg: &ToGame) -> bool {
        let ToGame::Join { uuid, saved, resume, .. } = msg else { return true };
        // (Who logs in again goes on where the old connection's player is.)
        if self.players.all().any(|p| p.snap.uuid == *uuid) {
            return true;
        }
        // (Two at once with one account: the first is saved and gone before the other comes.)
        if resume.is_none() && self.is_elsewhere(*uuid) {
            self.send_away_elsewhere(*uuid);
            return false;
        }
        match saved {
            Some(c) => match saved_place(c) {
                Some((d, [x, z])) => self.land_there(d, x, z),
                None => {
                    let (x, _, z) = self.world.spawn();
                    self.land_there(Dim::Overworld, x, z)
                }
            },
            None => self.spawn_ready(self.world.spawn_as_set()),
        }
    }

    /// Whether a place around the world spawn is found (`shared_spawn_pos` finds the same
    /// one) and there.
    fn spawn_ready(&mut self, spawn: SpawnPoint) -> bool {
        let here = self.dim();
        self.enter(spawn.dim);
        let spot = without_waiting(|| self.find_spawn(spawn.pos));
        if spot.is_none() {
            // Most often the first column it tries will do: what is needed around that one is
            // made along with it.
            let (x, z) = self.first_spawn_column(spawn.pos);
            self.world.ready(near_column(x, z, REACH));
        }
        self.enter(here);
        spot.is_some_and(|s| self.land_there(spawn.dim, s[0] as f64, s[2] as f64))
    }

    /// Whether the place a player respawns at (`respawn_target`) is known and there.
    fn respawn_ready(&mut self, id: i32) -> bool {
        if let Some(s) = self.players.get(&id).and_then(Spawn::of) {
            if !self.land_there(s.dim, s.pos[0] as f64, s.pos[2] as f64) {
                return false;
            }
            if matches!(self.find_respawn(id, false), Respawn::At(..)) {
                return true;
            }
        }
        self.spawn_ready(self.world.spawn_point())
    }

    // ---------- portals ----------

    /// Whether all is there that `portal_exit` looks at and builds on for someone at `pos` in
    /// the portal block `entry`.
    pub(super) fn exit_ready(&mut self, player: Option<i32>, pos: [f64; 3], kind: PortalKind, entry: P) -> bool {
        if self.land.all_wait() {
            return true;
        }
        self.reach(None);
        let from = self.dim();
        match (kind, from) {
            (PortalKind::Nether, _) => {
                let to = if from == Dim::Nether { Dim::Overworld } else { Dim::Nether };
                if !to.there() || to == Dim::Nether && !self.rules.bool("allow_entering_nether_using_portals") {
                    return true;
                }
                let approx = self.approximate_exit(pos, from, to);
                let there = self.worlds.get(to);
                // (Another machine may know of a portal there.)
                let all = || there.has_land_around(ChunkPos::of_block(approx[0], approx[2]), super::portal::search_chunks(to));
                if there.is_shared() && !on_behalf(from, pos, all) {
                    return false;
                }
                there.ready(super::portal::build_chunks(approx))
            }
            (PortalKind::End, Dim::End) => match player {
                Some(id) => self.respawn_ready(id),
                None => {
                    let at = self.world.spawn_point();
                    self.worlds.get(at.dim).ready([ChunkPos::of_block(at.pos[0], at.pos[2])])
                }
            },
            (PortalKind::End, _) => !Dim::End.there() || self.land_there(Dim::End, END_SPAWN[0] as f64, END_SPAWN[2] as f64),
            (PortalKind::Gateway, _) => self.gateway_ready(entry),
        }
    }

    /// Whether something other than a player stands in a portal whose far side is not there
    /// yet: it has no turn then.
    pub(super) fn held_by_portal(&mut self, id: i32) -> bool {
        let found = match self.mobs.list.get(&id) {
            Some(m) => at_portal(m),
            None => self.entities.get(&id).filter(|e| !e.rides()).and_then(|e| Some((e.pos, e.portal.inside?))),
        };
        found.is_some_and(|(pos, (kind, entry))| !self.exit_ready(None, pos, kind, entry))
    }

    /// The same for a projectile halfway through its turn: it stays there.
    pub(super) fn portal_holds(&mut self, m: &Mob) -> bool {
        at_portal(m).is_some_and(|(pos, (kind, entry))| !self.exit_ready(None, pos, kind, entry))
    }

    // ---------- around players ----------

    /// Every few seconds: keep the land around each player, and have what is missing of it
    /// made. That is what the player is shown (their connection asks for that itself), and all
    /// that ticks around them (block entities one chunk further out than entities) with its
    /// neighbours, even where the client sees less far.
    pub(super) fn keep_land(&mut self) {
        self.keep_land_of(0..TURNS);
    }

    /// The same for those whose turn it is.
    pub(super) fn keep_land_of(&mut self, due: Range<u64>) {
        let runs = self.s.simulation_distance.min(self.view_in(&self.worlds.get(Dim::Overworld))) + 2;
        Dim::every().filter_map(|d| self.worlds.opened(d)).for_each(|w| w.goes_on_within(runs));
        let (players, land) = (&self.players, &mut self.land);
        land.views.retain(|id, _| players.contains_key(id));
        for p in players.all().filter(|p| Turns::of(p.snap.id, &due)) {
            let Some(w) = self.worlds.opened(p.snap.dim) else { continue };
            let c = ChunkPos::of_block(block(p.snap.pos.x), block(p.snap.pos.z));
            let view = w.far_options().map_or(self.s.view_distance, |o| o.real_distance);
            // What the player is shown (their own tuned view distance once their connection
            // has said it), what a Java client keeps out of view, and what runs around them.
            let shown = if p.chunk_radius > 0 { p.chunk_radius.min(view) } else { view };
            w.keep_loaded(c, (shown + 1 + crate::java::KEPT).max(runs));
            // Somebody flies past faster than all of it can be made: what they see comes first, and
            // this is asked for once they are slower.
            if w.outrun(c) {
                land.views.remove(&p.snap.id);
                continue;
            }
            land.views.entry(p.snap.id).or_default().look(&w, c, runs);
            let missing = w.missing(c, runs);
            if missing.is_empty() {
                continue;
            }
            // (Not here: some may have to be read from the disk.)
            match tokio::runtime::Handle::try_current() {
                Ok(rt) => drop(rt.spawn_blocking(move || w.ask(&missing))),
                Err(_) => w.ask(&missing),
            }
        }
    }
}

/// Where a mob that is about to go through a portal stands, and which portal.
fn at_portal(m: &Mob) -> Option<([f64; 3], (PortalKind, P))> {
    m.portal.inside.filter(|_| mob::portal::can_use(m, false)).map(|p| (m.pos, p))
}

/// Whether somebody who joins shares the connection of another player.
fn is_guest(j: &ToGame) -> bool {
    matches!(j, ToGame::Join { bedrock: Some(b), .. } if b.sub > 0)
}

/// Where a saved player is (what `Player::load_nbt` makes of it).
fn saved_place(c: &Compound) -> Option<(Dim, [f64; 2])> {
    let [x, _, z] = c.list("Pos")? else { return None };
    let (x, z) = (x.as_f64()?, z.as_f64()?);
    Some((Player::saved_dim(c).unwrap_or(Some(Dim::Overworld))?, [x, z]))
}
