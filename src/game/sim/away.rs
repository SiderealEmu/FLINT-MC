//! Players who are away. Plugins look into what is saved of them, change it and move them
//! (`get-away-player`, `away-items`...), and that is what they find when they come back.
//!
//! What is taken out of a file stays here while somebody looks into it and a little longer.
//! Whoever joins has had their file read before the game hears of them (`Game::join_as`), so what
//! is newer here goes before it (`away_back`).

use super::plugins::{api_loc, api_mode, api_stack, game_dim, slot_stack};
use super::*;
use crate::nbt::{Compound, Tag};
use crate::plugin as pl;
use std::collections::BTreeMap;
use std::time::SystemTime;

/// For how many ticks what was written stays here: by then it is on the disk, and who read the
/// file before that is in the game.
const KEPT: u64 = 600;

/// Where a player is, in their file.
const PLACE: [&str; 7] = ["Pos", "Motion", "Rotation", "fall_distance", "OnGround", "Dimension", player::WORLD_NUMBER];

#[derive(Default)]
pub(super) struct Aways {
    /// Taken out of their files, each with an entity id that stands for them (`Store::Player`).
    pub open: BTreeMap<i32, Away>,
    /// The newest data of those who left or were written a moment ago.
    pub written: BTreeMap<Uuid, Written>,
    pub files: Files,
    pub tops: super::plugin_tops::Tops,
}

pub(super) struct Away {
    p: Box<Player>,
    /// When they were last here, in seconds since 1970.
    seen: u64,
    /// Where they were, as their file says it: also in a world that is not there now. None once
    /// a plugin moved them.
    place: Option<Compound>,
    changed: bool,
    /// The tick a plugin last asked for them.
    used: u64,
}

pub(super) struct Written {
    data: Arc<Compound>,
    seen: u64,
    tick: u64,
}

/// The files of players, written on threads of their own: one at a time, and always with the
/// newest there is.
#[derive(Default, Clone)]
pub(super) struct Files {
    waiting: Arc<parking_lot::Mutex<BTreeMap<Uuid, Job>>>,
    writing: Arc<parking_lot::Mutex<()>>,
    /// The time each file got when it was last written here.
    times: Arc<parking_lot::Mutex<BTreeMap<Uuid, SystemTime>>>,
}

struct Job {
    path: std::path::PathBuf,
    data: Data,
    /// The time the file is given (None: now).
    seen: Option<u64>,
}

enum Data {
    Whole(Arc<Compound>),
    /// To be finished by who writes it (`Player::save_later`).
    Rest(Box<dyn FnOnce() -> Compound + Send>),
}

impl Files {
    fn ask(&self, uuid: Uuid, job: Job) {
        self.waiting.lock().insert(uuid, job);
        let files = self.clone();
        tokio::task::spawn_blocking(move || files.write(uuid));
    }

    /// Whether nothing waits to be written.
    #[cfg(test)]
    pub fn idle(&self) -> bool {
        let _one = self.writing.lock();
        self.waiting.lock().is_empty()
    }

    /// Write all that waits: nobody else may get to it when the server stops.
    pub(super) fn finish(&self) {
        let all: Vec<Uuid> = self.waiting.lock().keys().copied().collect();
        for uuid in all {
            self.write(uuid);
        }
        // (And the one another thread is at.)
        drop(self.writing.lock());
    }

    /// Write what waits for this player, if another thread has not done so.
    fn write(&self, uuid: Uuid) {
        let _one = self.writing.lock();
        let Some(Job { path, data, seen }) = self.waiting.lock().remove(&uuid) else { return };
        let data = match data {
            Data::Whole(data) => data,
            Data::Rest(rest) => Arc::new(rest()),
        };
        if let Err(e) = player::write_file(&path, &data) {
            log::warn!("could not save {}: {e}", path.display());
            return;
        }
        // (The time of the file says when they were last here.)
        if let Some(seen) = seen {
            let time = SystemTime::UNIX_EPOCH + Duration::from_secs(seen);
            let _ = std::fs::File::options().write(true).open(&path).and_then(|f| f.set_modified(time));
        }
        if let Ok(time) = std::fs::metadata(&path).and_then(|m| m.modified()) {
            self.times.lock().insert(uuid, time);
        }
    }

    /// Whether somebody else changed this file since it was written here: whoever looks after
    /// the server, with an editor of their own.
    fn edited(&self, uuid: Uuid, path: &std::path::Path) -> bool {
        let Some(ours) = self.times.lock().get(&uuid).copied() else { return false };
        !self.waiting.lock().contains_key(&uuid) && std::fs::metadata(path).and_then(|m| m.modified()).is_ok_and(|t| t != ours)
    }
}

fn seconds(t: SystemTime) -> u64 {
    t.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Away {
    fn data(&self) -> Compound {
        let mut c = self.p.to_nbt();
        for k in PLACE {
            match self.place.as_ref().map(|p| p.get(k)) {
                Some(Some(v)) => c.insert(k, v.clone()),
                Some(None) => _ = c.remove(k),
                None => {}
            }
        }
        c
    }
}

impl Sim {
    /// Write a player's file. `now`: before going on.
    pub(super) fn save_player(&self, p: &Player, now: bool) -> Arc<Compound> {
        let data = Arc::new(p.to_nbt());
        self.write_player(p.snap.uuid, data.clone(), None, now);
        data
    }

    /// Have the files of all who are here written, each as they are now.
    pub(super) fn save_players_soon(&self) {
        self.players.all().for_each(|p| self.save_player_soon(p));
    }

    /// The same for one of them.
    pub(super) fn save_player_soon(&self, p: &Player) {
        let path = player::data_path(&self.world.dir, &p.snap.uuid);
        self.aways.files.ask(p.snap.uuid, Job { path, data: Data::Rest(Box::new(p.save_later())), seen: None });
    }

    fn write_player(&self, uuid: Uuid, data: Arc<Compound>, seen: Option<u64>, now: bool) {
        let job = Job { path: player::data_path(&self.world.dir, &uuid), data: Data::Whole(data), seen };
        if now {
            self.aways.files.waiting.lock().insert(uuid, job);
            self.aways.files.write(uuid);
        } else {
            self.aways.files.ask(uuid, job);
        }
    }

    /// A player left, and this was saved of them.
    pub(super) fn away_from_now(&mut self, uuid: Uuid, data: Arc<Compound>) {
        self.aways.written.insert(uuid, Written { data, seen: seconds(SystemTime::UNIX_EPOCH + crate::journal::date()), tick: self.tick });
    }

    /// Somebody joins: what they come back with, if it may be newer than their file.
    pub(super) fn away_back(&mut self, uuid: Uuid) -> Option<Compound> {
        let written = self.aways.written.remove(&uuid);
        if let Some(id) = self.away_id(uuid) {
            self.guests_leave(id);
            return self.aways.open.remove(&id).map(|a| a.data());
        }
        let path = player::data_path(&self.world.dir, &uuid);
        match written {
            Some(_) if self.aways.files.edited(uuid, &path) => player::read_file(&path),
            Some(w) => Some(Arc::unwrap_or_clone(w.data)),
            None => None,
        }
    }

    /// Nobody looks into this player's file any more, and what was kept of it here is let go.
    pub(super) fn close_away(&mut self, uuid: Uuid) {
        self.away_back(uuid);
    }

    /// Once in a while: write what plugins changed, and let go of what nobody needs any more.
    pub(super) fn tick_aways(&mut self) {
        if self.tick % 20 != 0 {
            return;
        }
        self.aways.tops.tidy(self.tick);
        if self.aways.open.is_empty() && self.aways.written.is_empty() {
            return;
        }
        self.write_aways(false);
        let watched: Vec<i32> =
            self.players.all().filter_map(|p| if let Some(Store::Player { id, .. }) = p.menu.sources.first() { Some(*id) } else { None }).collect();
        let tick = self.tick;
        self.aways.open.retain(|id, a| watched.contains(id) || a.used + 200 > tick);
        self.aways.written.retain(|_, w| w.tick + KEPT > tick);
        self.aways.files.times.lock().retain(|u, _| self.aways.written.contains_key(u));
    }

    pub(super) fn write_aways(&mut self, now: bool) {
        let changed: Vec<(Uuid, Compound, u64)> = self
            .aways
            .open
            .values_mut()
            .filter(|a| a.changed)
            .map(|a| {
                a.changed = false;
                (a.p.snap.uuid, a.data(), a.seen)
            })
            .collect();
        for (uuid, data, seen) in changed {
            let data = Arc::new(data);
            self.write_player(uuid, data.clone(), Some(seen), now);
            self.aways.written.insert(uuid, Written { data, seen, tick: self.tick });
        }
        if now {
            self.aways.files.finish();
        }
    }

    fn away_id(&self, uuid: Uuid) -> Option<i32> {
        self.aways.open.iter().find(|(_, a)| a.p.snap.uuid == uuid).map(|(id, _)| *id)
    }

    /// The items of somebody who is away, for the screen of who looks into them.
    pub(super) fn away_body(&self, id: i32) -> Option<&Player> {
        self.aways.open.get(&id).map(|a| &*a.p)
    }

    /// The same to change them.
    pub(super) fn away_body_mut(&mut self, id: i32) -> Option<&mut Player> {
        let tick = self.tick;
        self.aways.open.get_mut(&id).map(|a| {
            (a.changed, a.used) = (true, tick);
            &mut *a.p
        })
    }

    /// Take somebody who is away out of their file: the id that stands for them.
    fn away(&mut self, uuid: &str) -> Result<i32, String> {
        let uuid = Uuid::parse_str(uuid).map_err(|_| format!("{uuid} is not a UUID"))?;
        if self.players.all().any(|p| p.snap.uuid == uuid) {
            return Err("that player is online".into());
        }
        if let Some(id) = self.away_id(uuid) {
            if let Some(a) = self.aways.open.get_mut(&id) {
                a.used = self.tick;
            }
            return Ok(id);
        }
        let path = player::data_path(&self.world.dir, &uuid);
        let (data, seen) = match self.aways.written.get(&uuid).filter(|_| !self.aways.files.edited(uuid, &path)) {
            Some(w) => ((*w.data).clone(), w.seen),
            None => {
                let data = player::read_file(&path).ok_or("nobody with that UUID has been here")?;
                (data, std::fs::metadata(&path).and_then(|m| m.modified()).map_or(0, seconds))
            }
        };
        let id = self.alloc_id();
        let (x, y, z) = self.world.spawn();
        let snap = PlayerSnapshot {
            id,
            uuid,
            name: self.known_name(uuid).into(),
            edition: Edition::Java,
            pos: Pos { x, y, z, yaw: 0.0, pitch: 0.0, on_ground: true },
            gamemode: self.s.gamemode,
            properties: Arc::new([]),
            bedrock: None,
            skin: None,
            equipment: Default::default(),
            look: Default::default(),
            attrs: Default::default(),
            shoulders: [None; 2], on_body: None,
            list_name: None,
            list_order: 0,
            shown_name: None,
            op: false,
            chat_key: None,
            dim: Default::default(),
        };
        let mut place = Compound::new();
        for k in PLACE {
            if let Some(v) = data.get(k) {
                place.insert(k, v.clone());
            }
        }
        let mut p = Box::new(Player::new(snap, crate::game::post::post().0, self.s.gamemode));
        if let Some(pos) = p.load_nbt(data) {
            p.snap.pos = pos;
        }
        self.aways.open.insert(id, Away { p, seen, place: Some(place), changed: false, used: self.tick });
        Ok(id)
    }

    /// The name somebody last joined with; their UUID when nobody remembers.
    fn known_name(&self, uuid: Uuid) -> String {
        self.cmd.admin.known_as(uuid).unwrap_or_else(|| uuid.to_string())
    }

    // ---------- what plugins ask ----------

    /// Somebody who has been here, by name or UUID.
    pub(super) fn plug_known_player(&self, who: &str) -> Option<pl::KnownPlayer> {
        let uuid = Uuid::parse_str(who).ok();
        let is = |u: Uuid, name: &str| uuid.map_or_else(|| name.eq_ignore_ascii_case(who), |w| w == u);
        if let Some(p) = self.players.all().find(|p| is(p.snap.uuid, &p.snap.name)) {
            return Some(pl::KnownPlayer { uuid: p.snap.uuid.to_string(), name: p.snap.name.to_string(), online: Some(p.snap.id) });
        }
        if let Some(k) = self.cmd.admin.cache.iter().find(|k| is(k.uuid, &k.name)) {
            return Some(pl::KnownPlayer { uuid: k.uuid.to_string(), name: k.name.clone(), online: None });
        }
        // (Only so many names are remembered, and every file.)
        let uuid = uuid?;
        let here = self.aways.written.contains_key(&uuid) || player::is_there(&player::data_path(&self.world.dir, &uuid));
        here.then(|| pl::KnownPlayer { uuid: uuid.to_string(), name: uuid.to_string(), online: None })
    }

    pub(super) fn plug_known_players(&self) -> Vec<pl::KnownPlayer> {
        let online = |uuid: Uuid| self.players.all().find(|p| p.snap.uuid == uuid).map(|p| p.snap.id);
        self.cmd.admin.cache.iter().map(|k| pl::KnownPlayer { uuid: k.uuid.to_string(), name: k.name.clone(), online: online(k.uuid) }).collect()
    }

    pub(super) fn plug_away_player(&mut self, uuid: &str) -> Option<pl::AwayPlayer> {
        let id = self.away(uuid).ok()?;
        let Away { p, seen, .. } = self.aways.open.get(&id)?;
        Some(pl::AwayPlayer {
            uuid: p.snap.uuid.to_string(),
            name: p.snap.name.to_string(),
            location: api_loc(p.snap.pos, p.snap.dim),
            game_mode: api_mode(p.gamemode),
            health: p.health,
            food: p.food,
            level: p.xp_level,
            last_seen: *seen,
        })
    }

    pub(super) fn plug_away_items(&mut self, uuid: &str, items: pl::PlayerItems) -> Result<Vec<Option<pl::ItemStack>>, String> {
        let id = self.away(uuid)?;
        let Some(p) = self.away_body(id) else { return Ok(Vec::new()) };
        Ok(match items {
            pl::PlayerItems::Inventory => p.inv.slots[..=inventory::OFFHAND].iter().map(api_stack).collect(),
            pl::PlayerItems::EnderChest => p.ender.iter().map(api_stack).collect(),
        })
    }

    pub(super) fn plug_set_away_slot(&mut self, uuid: &str, items: pl::PlayerItems, slot: u8, item: Option<&pl::ItemStack>) -> Result<(), String> {
        let stack = slot_stack(item)?;
        let id = self.away(uuid)?;
        let (slot, last) = (slot as usize, if items == pl::PlayerItems::Inventory { inventory::OFFHAND } else { 26 });
        if slot > last {
            return Err(format!("slot {slot} is not 0..={last}"));
        }
        if let Some(p) = self.away_body_mut(id) {
            match items {
                pl::PlayerItems::Inventory => p.inv.set(slot, stack),
                pl::PlayerItems::EnderChest => p.ender[slot] = stack,
            }
        }
        Ok(())
    }

    pub(super) fn plug_open_away_items(&mut self, viewer: i32, uuid: &str, items: pl::PlayerItems, change: bool) -> Result<(), String> {
        let id = self.away(uuid)?;
        let name = self.away_body(id).map(|p| p.snap.name.to_string()).unwrap_or_default();
        let source = Store::Player { id, ender: items == pl::PlayerItems::EnderChest };
        self.plug_screen(viewer, Some(Tag::String(name)), |window| Menu::guest(window, source, change))
    }

    /// Have somebody come back at another place.
    pub(super) fn plug_move_away_player(&mut self, uuid: &str, to: pl::Location) -> Result<(), String> {
        let dim = game_dim(to.dimension);
        if !dim.there() {
            return Err("there is no such dimension".into());
        }
        if ![to.x, to.y, to.z].iter().all(|v| v.is_finite() && v.abs() < 30_000_000.0) || !to.yaw.is_finite() || !to.pitch.is_finite() {
            return Err("that is outside the world".into());
        }
        let id = self.away(uuid)?;
        let Some(p) = self.away_body_mut(id) else { return Ok(()) };
        p.snap.pos = Pos { x: to.x, y: to.y, z: to.z, yaw: to.yaw, pitch: to.pitch, on_ground: false };
        (p.snap.dim, p.fall_distance, p.melee.grounded) = (dim, 0.0, false);
        // What they rode when they left comes along: it is saved with them, and they sit on it.
        if let Some(Tag::Compound(mount)) = p.root_vehicle.as_mut().and_then(|r| r.get_mut("Entity")) {
            mount.insert("Pos", Tag::List(6, vec![Tag::Double(to.x), Tag::Double(to.y), Tag::Double(to.z)]));
        }
        if let Some(a) = self.aways.open.get_mut(&id) {
            a.place = None;
        }
        Ok(())
    }
}
