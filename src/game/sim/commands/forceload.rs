//! `/forceload` (vanilla `ForceLoadCommand`) and the chunk tickets of each dimension: the
//! chunks it forces, and those kept going for a while where something came out of a portal
//! or an ender pearl flies (vanilla `TicketType.PORTAL` and `ENDER_PEARL`). Saved like
//! vanilla's `TicketStorage` in the dimension's folder, under
//! `data/minecraft/chunk_tickets.dat`.

use super::bedrock_land::{AREA, TickingArea};
use super::*;
use crate::nbt::{Compound, Tag};
use crate::world::ChunkPos;
use crate::world::dim::Dim;
use parking_lot::Mutex;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Vanilla `ChunkMap.FORCED_TICKET_LEVEL`.
const FORCED_LEVEL: i32 = 31;
const MAX_CHUNKS: i64 = 256;
/// Chunk levels (vanilla `ChunkLevel`): a ticket's own chunk has the ticket's level, each
/// chunk further out one more. Entities tick up to 31, blocks up to 32, and chunks are
/// loaded up to 33.
const ENTITY_TICKING: i32 = 31;
const BLOCK_TICKING: i32 = 32;
const LOADED: i32 = 33;

/// Tickets that run out (vanilla `TicketType`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(in crate::game::sim) enum Ticket {
    /// Where an entity came out of a portal (`Entity.placePortalTicket`): 15 seconds.
    Portal,
    /// Around a player's ender pearl (`ServerPlayer.placeEnderPearlTicket`): 2 seconds.
    EnderPearl,
}

impl Ticket {
    /// `TicketType.timeout`.
    pub fn timeout(self) -> i64 {
        match self {
            Ticket::Portal => 300,
            Ticket::EnderPearl => 40,
        }
    }

    /// The ticket's level: 33 less the radius it is placed with (3 and 2).
    fn level(self) -> i32 {
        match self {
            Ticket::Portal => 30,
            Ticket::EnderPearl => 31,
        }
    }
}

#[derive(Default)]
pub(in crate::game::sim) struct Forced {
    /// The chunks `/forceload` keeps.
    pub chunks: BTreeSet<(i32, i32)>,
    /// Tickets that run out, by kind and chunk, with the ticks each has left.
    timed: BTreeMap<(Ticket, i32, i32), i64>,
    /// The chunks plugins keep, and which plugins do (`plugin_worlds.rs`). Never saved.
    plugins: BTreeMap<(i32, i32), BTreeSet<Box<str>>>,
    /// The chunks players keep loading around them, as of the last tick (vanilla's
    /// `PLAYER_LOADING` tickets); None before the first.
    players: Option<Vec<(i32, i32)>>,
    /// `levels` as commands see them (`settle`), and where they have changed since.
    settled: BTreeMap<(i32, i32), i32>,
    unsettled: Vec<(i32, i32)>,
    /// What was settled before a command made it so again (`settle_now`): a chunk that only now
    /// is there has no entities yet.
    before: BTreeMap<(i32, i32), i32>,
    /// Those of them that were waited for since.
    waited: Mutex<Vec<(i32, i32)>>,
    /// The levels asked for last (`ticket_level`), until players or tickets change: a place for
    /// each chunk of an area of 4 x 4, with the rest of its numbers (26 bits each), the view
    /// distance (9 bits) and the level (31 to 34 as 1 to 4; 0: none here).
    asked: [AtomicU64; 16],
    /// The level of every chunk a ticket reaches (33 and below).
    levels: BTreeMap<(i32, i32), i32>,
    /// Counts up whenever `levels` may have changed.
    pub version: u64,
    /// `/tickingarea`'s areas on Bedrock. Their chunks are among those of `plugins`.
    areas: Vec<TickingArea>,
    areas_dirty: bool,
    /// Tickets of kinds Flint does not use read from the file, written back unchanged.
    other: Vec<Tag>,
    path: PathBuf,
    dirty: bool,
}

/// Every dimension's forced chunks. `Sim::forced` reads as the active level's (`enter` in
/// levels.rs keeps `active` in step), so code running in a level sees that level's chunks.
#[derive(Default)]
pub(in crate::game::sim) struct ForcedLevels {
    pub by_dim: Vec<Forced>,
    pub active: usize,
}

impl std::ops::Deref for ForcedLevels {
    type Target = Forced;
    fn deref(&self) -> &Forced {
        &self.by_dim[self.active]
    }
}

impl std::ops::DerefMut for ForcedLevels {
    fn deref_mut(&mut self) -> &mut Forced {
        &mut self.by_dim[self.active]
    }
}

impl ForcedLevels {
    /// No tickets at all, and no files.
    pub fn blank() -> ForcedLevels {
        ForcedLevels { by_dim: Dim::every().map(|_| Forced::default()).collect(), active: Dim::Overworld.index() }
    }

    /// The world's tickets.
    pub fn load(world: &Path) -> ForcedLevels {
        ForcedLevels { by_dim: Dim::every().map(|d| Forced::of(world, d)).collect(), active: Dim::Overworld.index() }
    }

    /// Another dimension has this one's place: its tickets are its own.
    pub fn renew(&mut self, world: &Path, d: Dim) {
        self.by_dim[d.index()] = Forced::of(world, d);
    }

    pub fn save(&mut self) {
        for f in &mut self.by_dim {
            f.save();
        }
    }

}

impl Forced {
    /// A dimension's tickets, from its own folder. A file Flint wrote before at
    /// `<world>/data/minecraft/chunk_tickets.dat` is the overworld's.
    fn of(world: &Path, d: Dim) -> Forced {
        let path = d.folder(world).join("data/minecraft/chunk_tickets.dat");
        let old = world.join("data/minecraft/chunk_tickets.dat");
        if d == Dim::Overworld && !path.exists() && old.exists() {
            let mut f = Forced::load(&old);
            f.path = path;
            f.dirty = true;
            return f;
        }
        Forced::load(&path)
    }

    fn load(path: &Path) -> Forced {
        let mut f = Forced {
            chunks: BTreeSet::new(),
            timed: BTreeMap::new(),
            plugins: BTreeMap::new(),
            areas: Vec::new(),
            areas_dirty: false,
            levels: BTreeMap::new(),
            version: 0,
            players: None,
            settled: BTreeMap::new(),
            unsettled: Vec::new(),
            before: BTreeMap::new(),
            waited: Default::default(),
            asked: Default::default(),
            other: Vec::new(),
            path: path.to_path_buf(),
            dirty: false,
        };
        f.load_areas();
        let Ok(root) = crate::world::read_gzip_nbt(&f.path) else { return f };
        for t in root.compound("data").and_then(|d| d.list("tickets")).unwrap_or(&[]) {
            let Tag::Compound(c) = t else { continue };
            let kind = c.str("type").map(|s| s.strip_prefix("minecraft:").unwrap_or(s));
            match (kind, c.get("chunk_pos")) {
                (Some("forced"), Some(Tag::IntArray(p))) if p.len() == 2 => {
                    f.chunks.insert((p[0], p[1]));
                }
                (Some("portal"), Some(Tag::IntArray(p))) if p.len() == 2 => {
                    f.timed.insert((Ticket::Portal, p[0], p[1]), c.long("ticks_left").unwrap_or(0).max(0));
                }
                _ => f.other.push(t.clone()),
            }
        }
        for c in f.chunks.clone() {
            f.refresh(c);
        }
        for (_, x, z) in f.timed.keys().copied().collect::<Vec<_>>() {
            f.refresh((x, z));
        }
        f
    }

    /// The level tickets give a chunk (34 and up: none does).
    fn level_of(&self, (x, z): (i32, i32)) -> i32 {
        let mut best = LOADED + 1;
        for dx in -2..=2i32 {
            for dz in -2..=2i32 {
                let d = dx.abs().max(dz.abs());
                let c = (x + dx, z + dz);
                if FORCED_LEVEL + d < best && (self.chunks.contains(&c) || self.plugins.contains_key(&c)) {
                    best = FORCED_LEVEL + d;
                }
            }
        }
        for &(t, tx, tz) in self.timed.keys() {
            best = best.min(t.level() + (tx - x).abs().max((tz - z).abs()));
        }
        best
    }

    /// Work out the levels around a chunk again after a ticket came or went there.
    fn refresh(&mut self, at: (i32, i32)) {
        self.refresh_all(&[at]);
    }

    fn refresh_all(&mut self, at: &[(i32, i32)]) {
        self.version += 1;
        let around = |&(x, z): &(i32, i32)| (-3..=3).flat_map(move |dx| (-3..=3).map(move |dz| (x + dx, z + dz)));
        for c in at.iter().flat_map(around).collect::<BTreeSet<_>>() {
            let l = self.level_of(c);
            if l <= LOADED {
                self.levels.insert(c, l);
            } else {
                self.levels.remove(&c);
            }
            self.unsettled.push(c);
        }
    }

    /// The tickets on land that others have now are theirs.
    pub fn hand_over(&mut self, whose: impl Fn((i32, i32)) -> Option<usize>, to: &mut [Forced]) {
        let mut moved = BTreeMap::<usize, Vec<(i32, i32)>>::new();
        for c in self.chunks.extract_if(.., |c| whose(*c).is_some()) {
            let a = whose(c).expect("it goes");
            to[a].chunks.insert(c);
            moved.entry(a).or_default().push(c);
        }
        for (k, left) in self.timed.extract_if(.., |k, _| whose((k.1, k.2)).is_some()) {
            let a = whose((k.1, k.2)).expect("it goes");
            to[a].timed.insert(k, left);
            moved.entry(a).or_default().push((k.1, k.2));
        }
        for (c, by) in self.plugins.extract_if(.., |c, _| whose(*c).is_some()) {
            let a = whose(c).expect("it goes");
            to[a].plugins.insert(c, by);
            moved.entry(a).or_default().push(c);
        }
        for (a, at) in moved {
            to[a].dirty |= self.dirty;
            to[a].refresh_all(&at);
            self.refresh_all(&at);
        }
    }

    /// Whether it keeps any chunk going.
    pub fn any(&self) -> bool {
        !self.levels.is_empty()
    }

    /// Those of an area, about to get the tickets on its land.
    pub fn goes_beside(&mut self, all: &Forced) {
        self.players.clone_from(&all.players);
    }

    /// Those of an area have come back.
    pub fn after(&mut self, of: &mut Forced) {
        self.dirty |= std::mem::take(&mut of.dirty);
    }

    /// Keep chunks for a plugin as `/forceload` would, or no longer.
    pub fn hold(&mut self, plugin: &str, chunks: &[(i32, i32)], on: bool) {
        for c in chunks {
            if on {
                self.plugins.entry(*c).or_default().insert(plugin.into());
            } else if let Some(by) = self.plugins.get_mut(c) {
                by.remove(plugin);
                if by.is_empty() {
                    self.plugins.remove(c);
                }
            }
        }
        self.refresh_all(chunks);
    }

    /// Whether a plugin keeps a chunk.
    pub fn holds(&self, plugin: &str, c: (i32, i32)) -> bool {
        self.plugins.get(&c).is_some_and(|by| by.contains(plugin))
    }

    /// How many chunks a plugin keeps here.
    pub fn held_by(&self, plugin: &str) -> usize {
        self.plugins.values().filter(|by| by.contains(plugin)).count()
    }

    /// No plugin keeps anything any more.
    pub fn let_go(&mut self) {
        let chunks: Vec<(i32, i32)> = self.plugins.keys().copied().collect();
        self.plugins.retain(|_, by| {
            by.retain(|p| p.starts_with(AREA));
            !by.is_empty()
        });
        self.refresh_all(&chunks);
    }

    pub fn areas(&self) -> &[TickingArea] {
        &self.areas
    }

    pub fn add_area(&mut self, a: TickingArea) {
        self.hold(&a.holder(), &a.chunks(), true);
        self.areas.push(a);
        self.areas_dirty = true;
    }

    pub fn remove_area(&mut self, name: &str) {
        for a in self.areas.extract_if(.., |a| a.name == name).collect::<Vec<_>>() {
            self.hold(&a.holder(), &a.chunks(), false);
            self.areas_dirty = true;
        }
    }

    pub fn preload_area(&mut self, name: &str, on: bool) {
        for a in self.areas.iter_mut().filter(|a| a.name == name) {
            a.preload = on;
            self.areas_dirty = true;
        }
    }

    /// Where the areas of `/tickingarea` are kept: `data/flint/ticking_areas.dat` of the dimension.
    fn areas_path(&self) -> Option<PathBuf> {
        self.path.ancestors().nth(2).filter(|p| !p.as_os_str().is_empty()).map(|p| p.join("flint/ticking_areas.dat"))
    }

    fn load_areas(&mut self) {
        let Some(root) = self.areas_path().and_then(|p| crate::world::read_gzip_nbt(&p).ok()) else { return };
        for a in root.list("areas").unwrap_or(&[]).iter().filter_map(Tag::as_compound).filter_map(TickingArea::read) {
            self.add_area(a);
        }
        self.areas_dirty = false;
    }

    fn save_areas(&mut self) {
        let Some(path) = self.areas_path().filter(|_| self.areas_dirty) else { return };
        let mut root = Compound::new();
        root.insert("areas", Tag::List(10, self.areas.iter().map(|a| Tag::Compound(a.write())).collect()));
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match crate::world::write_gzip_nbt(&path, &root) {
            Ok(()) => self.areas_dirty = false,
            Err(e) => log::warn!("could not save {}: {e}", path.display()),
        }
    }

    /// This one does not.
    pub fn let_go_of(&mut self, plugin: &str) {
        let chunks: Vec<(i32, i32)> = self.plugins.iter().filter(|(_, by)| by.contains(plugin)).map(|(c, _)| *c).collect();
        if !chunks.is_empty() {
            self.hold(plugin, &chunks, false);
        }
    }

    /// Whether tickets make a chunk's entities tick.
    pub fn entities_tick(&self, c: (i32, i32)) -> bool {
        !self.levels.is_empty() && self.levels.get(&c).is_some_and(|&l| l <= ENTITY_TICKING)
    }

    pub fn whose_entities_tick(&self) -> impl Iterator<Item = (i32, i32)> {
        self.levels.iter().filter(|&(_, &l)| l <= ENTITY_TICKING).map(|(&c, _)| c)
    }

    /// Whether tickets make a chunk's blocks and block entities tick.
    pub fn blocks_tick(&self, c: (i32, i32)) -> bool {
        !self.levels.is_empty() && self.levels.get(&c).is_some_and(|&l| l <= BLOCK_TICKING)
    }

    /// `DistanceManager.runAllUpdates`: from now on chunks have the levels tickets give them.
    fn settle(&mut self) {
        self.settle_now();
        self.before.clear();
        self.waited.get_mut().clear();
    }

    /// The same in the middle of a command or function, as when `/forceload add` waits for a
    /// chunk that is not there.
    fn settle_now(&mut self) {
        if self.unsettled.is_empty() {
            return;
        }
        for c in self.unsettled.drain(..) {
            let old = match self.levels.get(&c) {
                Some(&l) => self.settled.insert(c, l),
                None => self.settled.remove(&c),
            };
            self.before.entry(c).or_insert(old.unwrap_or(LOADED + 1));
        }
        self.asked = Default::default();
    }

    /// Whether a chunk that is there now was so already before `settle_now`.
    fn was_there(&self, c: (i32, i32), view: i32) -> bool {
        self.before.get(&c).is_none_or(|l| *l <= LOADED) || self.near_players(c, view) <= LOADED
    }

    /// A command waits for a chunk to be finished. Whether it was so already.
    fn wait_for(&self, c: (i32, i32), view: i32) -> bool {
        if self.was_there(c, view) {
            return true;
        }
        let mut waited = self.waited.lock();
        let already = waited.contains(&c);
        if !already {
            waited.push(c);
        }
        already
    }

    /// The level tickets and players give a chunk (vanilla `ChunkHolder.getTicketLevel`), told
    /// as `ENTITY_TICKING` if it is less and `LOADED + 1` if it is more.
    fn ticket_level(&self, c: (i32, i32), view: i32) -> i32 {
        let kept = &self.asked[((c.0 & 3) << 2 | c.1 & 3) as usize];
        let part = |v: i32| (v >> 2) as u64 & 0x3ff_ffff;
        let key = part(c.0) << 38 | part(c.1) << 12 | (view as u64 & 0x1ff) << 3;
        let known = kept.load(Relaxed);
        if known & !7 == key && known & 7 != 0 {
            let level = ENTITY_TICKING - 1 + (known & 7) as i32;
            #[cfg(test)]
            assert_eq!(level, self.find_level(c, view).clamp(ENTITY_TICKING, LOADED + 1), "a level is kept too long");
            return level;
        }
        let level = self.find_level(c, view).clamp(ENTITY_TICKING, LOADED + 1);
        kept.store(key | (level - ENTITY_TICKING + 1) as u64, Relaxed);
        level
    }

    /// The level players give a chunk.
    fn near_players(&self, c: (i32, i32), view: i32) -> i32 {
        let far = |&(x, z): &(i32, i32)| (x - c.0).abs().max((z - c.1).abs());
        self.players.iter().flatten().map(far).min().map_or(LOADED + 1, |d| FORCED_LEVEL + (d - view).max(0))
    }

    fn find_level(&self, c: (i32, i32), view: i32) -> i32 {
        self.near_players(c, view).min(self.settled.get(&c).copied().unwrap_or(LOADED + 1))
    }

    /// Every chunk tickets keep loaded.
    pub fn held(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.levels.keys().copied()
    }

    /// `TicketStorage.addTicket`: a new ticket, or a full countdown again for the one there.
    fn add_ticket(&mut self, t: Ticket, c: (i32, i32)) -> bool {
        self.dirty |= t == Ticket::Portal;
        let new = self.timed.insert((t, c.0, c.1), t.timeout()).is_none();
        if new {
            self.refresh(c);
        }
        new
    }

    /// `TicketStorage.purgeStaleTickets`: tickets count down while their chunk is loaded.
    fn purge(&mut self, loaded: impl Fn(ChunkPos) -> bool) {
        if self.timed.is_empty() {
            return;
        }
        let mut gone = Vec::new();
        for (&(t, x, z), left) in &mut self.timed {
            if loaded(ChunkPos { x, z }) {
                *left -= 1;
                if *left < 0 {
                    gone.push((t, x, z));
                }
            }
        }
        for k in gone {
            self.timed.remove(&k);
            self.dirty = true;
            self.refresh((k.1, k.2));
        }
    }

    pub fn save(&mut self) {
        self.save_areas();
        if !self.dirty {
            return;
        }
        let mut list = self.other.clone();
        for &(x, z) in &self.chunks {
            let mut c = Compound::new();
            c.insert("chunk_pos", Tag::IntArray(vec![x, z]));
            c.insert("type", Tag::String("minecraft:forced".into()));
            c.insert("level", Tag::Int(FORCED_LEVEL));
            list.push(Tag::Compound(c));
        }
        // Portal tickets are kept over a restart, those of ender pearls are not.
        for (&(t, x, z), &left) in self.timed.iter().filter(|((t, ..), _)| *t == Ticket::Portal) {
            let mut c = Compound::new();
            c.insert("chunk_pos", Tag::IntArray(vec![x, z]));
            c.insert("type", Tag::String("minecraft:portal".into()));
            c.insert("level", Tag::Int(t.level()));
            c.insert("ticks_left", Tag::Long(left));
            list.push(Tag::Compound(c));
        }
        let mut d = Compound::new();
        d.insert("tickets", Tag::List(10, list));
        let mut root = Compound::new();
        root.insert("data", Tag::Compound(d));
        root.insert("DataVersion", Tag::Int(crate::data::generated::DATA_VERSION));
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match crate::world::write_gzip_nbt(&self.path, &root) {
            Ok(()) => self.dirty = false,
            Err(e) => log::warn!("could not save {}: {e}", self.path.display()),
        }
    }

    /// Vanilla `setChunkForced`: true if it changed.
    pub(in crate::game::sim) fn set(&mut self, x: i32, z: i32, on: bool) -> bool {
        let changed = if on { self.chunks.insert((x, z)) } else { self.chunks.remove(&(x, z)) };
        if changed {
            self.dirty = true;
            self.refresh((x, z));
        }
        changed
    }
}

/// Vanilla `ChunkPos.toString`.
fn chunk_str(x: i32, z: i32) -> String {
    format!("[{x}, {z}]")
}

/// Vanilla `ChunkPos.pack` (the order `/forceload query` lists chunks in).
fn pack(&(x, z): &(i32, i32)) -> i64 {
    (x as u32 as i64) | ((z as u32 as i64) << 32)
}

impl Sim {
    /// Whether tickets keep any chunk of any dimension loaded (they stay loaded with nobody
    /// online).
    pub(in crate::game::sim) fn has_forced_chunks(&self) -> bool {
        Dim::every().any(|d| self.any_forced(d))
    }

    /// Keep the chunks tickets hold loaded (generating them if needed, without waiting).
    pub(in crate::game::sim) fn keep_forced_loaded(&self) {
        for (x, z) in self.forced.held() {
            self.world.load_if_ready(ChunkPos { x, z });
        }
    }

    /// `ServerChunkCache.addTicketWithRadius` for tickets that run out, on the active
    /// level: the chunks around a block stay loaded and tick for a while.
    pub(in crate::game::sim) fn place_ticket(&mut self, t: Ticket, at: [i32; 3]) {
        let c = (at[0] >> 4, at[2] >> 4);
        if self.forced.add_ticket(t, c) {
            let r = LOADED - t.level();
            for dx in -r..=r {
                for dz in -r..=r {
                    self.world.load_if_ready(ChunkPos { x: c.0 + dx, z: c.1 + dz });
                }
            }
        }
    }

    /// `MinecraftServer.prepareLevels`, in the very first tick: what tickets hold is there before anything happens, so
    /// that `#load` functions find their blocks and machines go on where they stopped. Whether this is that tick.
    pub(in crate::game::sim) fn prepare_levels(&mut self) -> bool {
        let first = self.forced.players.is_none();
        if first {
            self.prepare_land();
            self.players_hold_chunks();
        }
        first
    }

    pub(in crate::game::sim) fn prepare_land(&mut self) {
        let (mut due, worlds) = (Vec::new(), self.worlds.clone());
        self.each_forced(|d, f| {
            // (Whoever goes to a world that a plugin is just making waits for it.)
            if d.there() && !worlds.opening(d) {
                due.extend(f.held().map(|(x, z)| (d, ChunkPos { x, z })));
            }
        });
        // (Those that lie on the disk come at once, the others are made side by side.)
        due.retain(|&(d, c)| !worlds.get(d).load_if_ready(c));
        due.sort_unstable_by_key(|(d, c)| (d.index(), c.x, c.z));
        for (d, c) in due {
            worlds.get(d).read_chunk(c, |_| ());
        }
    }

    /// Where the players are now, for `chunk_there` (at the end of each tick, as vanilla's
    /// tickets follow a player's tick).
    pub(in crate::game::sim) fn players_hold_chunks(&mut self) {
        let spectators = self.rules.bool("spectators_generate_chunks");
        let mut there = std::collections::HashMap::<Dim, Vec<(i32, i32)>>::new();
        for p in self.players.all().filter(|p| p.keeps_going(spectators)) {
            there.entry(p.snap.dim).or_default().push(p.chunk());
        }
        self.each_forced(|d, f| {
            f.settle();
            let players = f.players.get_or_insert_default();
            players.clear();
            players.extend(there.get(&d).into_iter().flatten());
            f.asked = Default::default();
        });
    }

    /// What came in between ticks finds the chunks that were forced before it.
    pub(in crate::game::sim) fn settle_tickets(&mut self) {
        self.each_forced(|_, f| f.settle());
    }

    /// The level tickets give a chunk of the active dimension.
    fn chunk_level(&self, c: ChunkPos) -> i32 {
        let arena = if self.arena_active() { ENTITY_TICKING + (c.x.abs().max(c.z.abs()) - super::super::dragon_fight::ARENA_RADIUS + 2).max(0) } else { LOADED + 1 };
        self.forced.ticket_level((c.x, c.z), self.view_in(&self.world)).min(arena)
    }

    /// `ServerChunkCache.hasChunk`, what commands ask before they touch blocks: a chunk
    /// that only happens to be in memory still does not count. (Before the first tick what
    /// is in memory does.)
    pub(in crate::game::sim) fn chunk_there(&self, c: ChunkPos) -> bool {
        if self.forced.players.is_none() {
            return self.world.is_loaded(c);
        }
        if self.chunk_level(c) > LOADED {
            return false;
        }
        // (Vanilla waits for it too.)
        self.forced.wait_for((c.x, c.z), self.view_in(&self.world));
        if !self.near.has(c) && !self.world.is_loaded(c) {
            self.world.read_chunk(c, |_| ());
        }
        true
    }

    /// Whether tickets or players hold a chunk, be it in memory yet or not.
    pub(in crate::game::sim) fn chunk_held(&self, c: ChunkPos) -> bool {
        self.forced.players.is_none() || self.chunk_level(c) <= LOADED
    }

    /// Whether the entities in a chunk can be found: not yet in the tick a command waited for it.
    pub(super) fn chunk_shown(&self, c: ChunkPos) -> bool {
        self.chunk_held(c) && self.forced.was_there((c.x, c.z), self.view_in(&self.world))
    }

    /// `ExecuteCommand.isChunkLoaded`: its entities tick, or would if someone were near.
    pub(super) fn chunk_running(&self, c: ChunkPos) -> bool {
        self.world.is_loaded(c) && (self.forced.players.is_none() || self.chunk_level(c) <= ENTITY_TICKING && self.forced.was_there((c.x, c.z), self.view_in(&self.world)))
    }

    /// Count the active level's tickets down (once per level tick).
    pub(in crate::game::sim) fn purge_tickets(&mut self) {
        let world = self.world.clone();
        self.forced.purge(|c| world.is_loaded(c));
    }

    /// The source's dimension's chunks (the command runs in that level).
    pub(super) fn cmd_forceload(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let path = a.path();
        let dimension = src.dim.key();
        match path.get(1).copied() {
            Some("query") if a.has("pos") => {
                let [x, z] = self.column_pos(a, "pos", src)?;
                let (cx, cz) = (x >> 4, z >> 4);
                if self.forced.chunks.contains(&(cx, cz)) {
                    ok!(self, src, Text::tr("commands.forceload.query.success", vec![t(chunk_str(cx, cz)), t(dimension)]), false);
                    Ok(1)
                } else {
                    Err(CmdError::tr("commands.forceload.query.failure", vec![t(chunk_str(cx, cz)), t(dimension)]))
                }
            }
            Some("query") => {
                let mut list: Vec<(i32, i32)> = self.forced.chunks.iter().copied().collect();
                list.sort_by_key(pack);
                let n = list.len();
                if n == 0 {
                    self.fail(src, Text::tr("commands.forceload.added.none", vec![t(dimension)]));
                    return Ok(0);
                }
                let joined = list.iter().map(|&(x, z)| chunk_str(x, z)).collect::<Vec<_>>().join(", ");
                let msg = if n == 1 { Text::tr("commands.forceload.list.single", vec![t(dimension), t(joined)]) } else { Text::tr("commands.forceload.list.multiple", vec![t(n), t(dimension), t(joined)]) };
                ok!(self, src, msg, false);
                Ok(n as i32)
            }
            Some("remove") if path.get(2) == Some(&"all") => {
                let all: Vec<(i32, i32)> = self.forced.chunks.iter().copied().collect();
                for (x, z) in all {
                    self.forced.set(x, z, false);
                }
                ok!(self, src, Text::tr("commands.forceload.removed.all", vec![t(dimension)]), true);
                Ok(0)
            }
            Some(op) => {
                let add = op == "add";
                let from = self.column_pos(a, "from", src)?;
                let to = if a.has("to") { self.column_pos(a, "to", src)? } else { from };
                let (min_x, min_z, max_x, max_z) = (from[0].min(to[0]), from[1].min(to[1]), from[0].max(to[0]), from[1].max(to[1]));
                if min_x < -30_000_000 || min_z < -30_000_000 || max_x >= 30_000_000 || max_z >= 30_000_000 {
                    return Err(CmdError::key("argument.pos.outofworld"));
                }
                let (cx0, cz0, cx1, cz1) = (min_x >> 4, min_z >> 4, max_x >> 4, max_z >> 4);
                let count = (cx1 - cx0 + 1) as i64 * (cz1 - cz0 + 1) as i64;
                if count > MAX_CHUNKS {
                    return Err(CmdError::tr("commands.forceload.toobig", vec![t(MAX_CHUNKS), t(count)]));
                }
                let mut changed = Vec::new();
                for x in cx0..=cx1 {
                    for z in cz0..=cz1 {
                        if self.forced.set(x, z, add) {
                            changed.push((x, z));
                            // (`ServerLevel.setChunkForced` waits for the chunk: if it is not there
                            // yet, or came in this tick and is not finished, all that was forced is
                            // there from now on. Flint waits when somebody looks at its blocks.)
                            let view = self.view_in(&self.world);
                            if add && self.forced.players.is_some() && !(self.chunk_level(ChunkPos { x, z }) <= LOADED && self.forced.wait_for((x, z), view)) {
                                self.forced.settle_now();
                                self.forced.wait_for((x, z), view);
                            }
                        }
                    }
                }
                if add {
                    self.keep_forced_loaded();
                }
                let key = if add { "added" } else { "removed" };
                match changed.len() {
                    0 => Err(CmdError::key(format!("commands.forceload.{key}.failure"))),
                    1 => {
                        let (x, z) = changed[0];
                        ok!(self, src, Text::tr(&format!("commands.forceload.{key}.single"), vec![t(chunk_str(x, z)), t(dimension)]), true);
                        Ok(1)
                    }
                    n => {
                        ok!(self, src, Text::tr(&format!("commands.forceload.{key}.multiple"), vec![t(n), t(dimension), t(chunk_str(cx0, cz0)), t(chunk_str(cx1, cz1))]), true);
                        Ok(n as i32)
                    }
                }
            }
            None => Err(CmdError::key("command.unknown.argument")),
        }
    }

    /// A `column_pos` argument (block x, z).
    fn column_pos(&self, a: &Args, name: &str, src: &Source) -> CResult<[i32; 2]> {
        let [x, z] = self.arg_vec2(a, name, src)?;
        Ok([x.floor() as i32, z.floor() as i32])
    }
}
