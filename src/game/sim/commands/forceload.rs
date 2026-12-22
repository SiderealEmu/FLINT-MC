//! `/forceload` (vanilla `ForceLoadCommand`) and the chunk tickets of each dimension: the
//! chunks it forces, and those kept going for a while where something came out of a portal
//! or an ender pearl flies (vanilla `TicketType.PORTAL` and `ENDER_PEARL`). Saved like
//! vanilla's `TicketStorage` in the dimension's folder, under
//! `data/minecraft/chunk_tickets.dat`.

use super::*;
use crate::nbt::{Compound, Tag};
use crate::world::ChunkPos;
use crate::world::dim::Dim;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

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

pub(in crate::game::sim) struct Forced {
    /// The chunks `/forceload` keeps.
    pub chunks: BTreeSet<(i32, i32)>,
    /// Tickets that run out, by kind and chunk, with the ticks each has left.
    timed: BTreeMap<(Ticket, i32, i32), i64>,
    /// The chunks plugins keep, and which plugins do (`plugin_worlds.rs`). Never saved.
    plugins: BTreeMap<(i32, i32), BTreeSet<Box<str>>>,
    /// The level of every chunk a ticket reaches (33 and below).
    levels: BTreeMap<(i32, i32), i32>,
    /// Tickets of kinds Flint does not use read from the file, written back unchanged.
    other: Vec<Tag>,
    path: PathBuf,
    dirty: bool,
}

/// Every dimension's forced chunks. `cmd.forced` reads as the active level's (`enter` in
/// levels.rs keeps `active` in step), so code running in a level sees that level's chunks.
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

    /// Whether tickets keep any chunk of dimension `d` going.
    pub fn any_in(&self, d: Dim) -> bool {
        !self.by_dim[d.index()].levels.is_empty()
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
            levels: BTreeMap::new(),
            other: Vec::new(),
            path: path.to_path_buf(),
            dirty: false,
        };
        let Ok(root) = crate::world::read_gzip_nbt(&f.path) else { return f };
        for t in root.compound("data").and_then(|d| d.list("tickets")).unwrap_or(&[]) {
            let Tag::Compound(c) = t else { continue };
            let kind = c.str("type").map(|s| s.strip_prefix("minecraft:").unwrap_or(s));
            match (kind, c.get("chunk_pos")) {
                (Some("forced"), Some(Tag::IntArray(p))) if p.len() == 2 => {
                    f.chunks.insert((p[0], p[1]));
                }
                (Some("portal"), Some(Tag::IntArray(p))) if p.len() == 2 => {
                    f.timed.insert((Ticket::Portal, p[0], p[1]), c.int("ticks_left").unwrap_or(0).max(0));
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
        let around = |&(x, z): &(i32, i32)| (-3..=3).flat_map(move |dx| (-3..=3).map(move |dz| (x + dx, z + dz)));
        for c in at.iter().flat_map(around).collect::<BTreeSet<_>>() {
            let l = self.level_of(c);
            if l <= LOADED {
                self.levels.insert(c, l);
            } else {
                self.levels.remove(&c);
            }
        }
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
        let chunks: Vec<(i32, i32)> = std::mem::take(&mut self.plugins).into_keys().collect();
        self.refresh_all(&chunks);
    }

    /// Whether tickets make a chunk's entities tick.
    pub fn entities_tick(&self, c: (i32, i32)) -> bool {
        !self.levels.is_empty() && self.levels.get(&c).is_some_and(|&l| l <= ENTITY_TICKING)
    }

    /// Whether tickets make a chunk's blocks and block entities tick.
    pub fn blocks_tick(&self, c: (i32, i32)) -> bool {
        !self.levels.is_empty() && self.levels.get(&c).is_some_and(|&l| l <= BLOCK_TICKING)
    }

    /// Every chunk tickets keep loaded.
    pub fn held(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.levels.keys().copied()
    }

    /// Whether there is no ticket at all.
    pub fn is_empty(&self) -> bool {
        self.levels.is_empty()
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
        self.cmd.forced.by_dim.iter().any(|f| !f.levels.is_empty())
    }

    /// Keep the chunks tickets hold loaded (generating them if needed, without waiting).
    pub(in crate::game::sim) fn keep_forced_loaded(&self) {
        for (x, z) in self.cmd.forced.held() {
            self.world.load_if_ready(ChunkPos { x, z });
        }
    }

    /// `ServerChunkCache.addTicketWithRadius` for tickets that run out, on the active
    /// level: the chunks around a block stay loaded and tick for a while.
    pub(in crate::game::sim) fn place_ticket(&mut self, t: Ticket, at: [i32; 3]) {
        let c = (at[0] >> 4, at[2] >> 4);
        if self.cmd.forced.add_ticket(t, c) {
            let r = LOADED - t.level();
            for dx in -r..=r {
                for dz in -r..=r {
                    self.world.load_if_ready(ChunkPos { x: c.0 + dx, z: c.1 + dz });
                }
            }
        }
    }

    /// Count the active level's tickets down (once per level tick).
    pub(in crate::game::sim) fn purge_tickets(&mut self) {
        let world = self.world.clone();
        self.cmd.forced.purge(|c| world.is_loaded(c));
    }

    /// The source's dimension's chunks (the command runs in that level).
    pub(super) fn cmd_forceload(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let path = a.path();
        let dimension = src.dim.key();
        match path.get(1).copied() {
            Some("query") if a.has("pos") => {
                let [x, z] = self.column_pos(a, "pos", src)?;
                let (cx, cz) = (x >> 4, z >> 4);
                if self.cmd.forced.chunks.contains(&(cx, cz)) {
                    self.ok(src, Text::tr("commands.forceload.query.success", vec![t(chunk_str(cx, cz)), t(dimension)]), false);
                    Ok(1)
                } else {
                    Err(CmdError::tr("commands.forceload.query.failure", vec![t(chunk_str(cx, cz)), t(dimension)]))
                }
            }
            Some("query") => {
                let mut list: Vec<(i32, i32)> = self.cmd.forced.chunks.iter().copied().collect();
                list.sort_by_key(pack);
                let n = list.len();
                if n == 0 {
                    self.fail(src, Text::tr("commands.forceload.added.none", vec![t(dimension)]));
                    return Ok(0);
                }
                let joined = list.iter().map(|&(x, z)| chunk_str(x, z)).collect::<Vec<_>>().join(", ");
                let msg = if n == 1 { Text::tr("commands.forceload.list.single", vec![t(dimension), t(joined)]) } else { Text::tr("commands.forceload.list.multiple", vec![t(n), t(dimension), t(joined)]) };
                self.ok(src, msg, false);
                Ok(n as i32)
            }
            Some("remove") if path.get(2) == Some(&"all") => {
                let all: Vec<(i32, i32)> = self.cmd.forced.chunks.iter().copied().collect();
                for (x, z) in all {
                    self.cmd.forced.set(x, z, false);
                }
                self.ok(src, Text::tr("commands.forceload.removed.all", vec![t(dimension)]), true);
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
                        if self.cmd.forced.set(x, z, add) {
                            changed.push((x, z));
                        }
                    }
                }
                if add {
                    self.keep_forced_loaded();
                }
                let key = if add { "added" } else { "removed" };
                match changed.len() {
                    0 => Err(CmdError::key(&format!("commands.forceload.{key}.failure"))),
                    1 => {
                        let (x, z) = changed[0];
                        self.ok(src, Text::tr(&format!("commands.forceload.{key}.single"), vec![t(chunk_str(x, z)), t(dimension)]), true);
                        Ok(1)
                    }
                    n => {
                        self.ok(src, Text::tr(&format!("commands.forceload.{key}.multiple"), vec![t(n), t(dimension), t(chunk_str(cx0, cz0)), t(chunk_str(cx1, cz1))]), true);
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
