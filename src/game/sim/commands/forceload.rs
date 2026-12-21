//! `/forceload` (vanilla `ForceLoadCommand`) and the force-loaded chunks of each dimension,
//! saved like vanilla's `TicketStorage` in the dimension's folder, under
//! `data/minecraft/chunk_tickets.dat` (`forced` tickets).

use super::*;
use crate::nbt::{Compound, Tag};
use crate::world::ChunkPos;
use crate::world::dim::Dim;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Vanilla `ChunkMap.FORCED_TICKET_LEVEL`.
const FORCED_LEVEL: i32 = 31;
const MAX_CHUNKS: i64 = 256;

pub(in crate::game::sim) struct Forced {
    pub chunks: BTreeSet<(i32, i32)>,
    /// Tickets of other kinds read from the file (portals...), written back unchanged.
    other: Vec<Tag>,
    path: PathBuf,
    dirty: bool,
}

/// Every dimension's forced chunks. `cmd.forced` reads as the active level's (`enter` in
/// levels.rs keeps `active` in step), so code running in a level sees that level's chunks.
pub(in crate::game::sim) struct ForcedLevels {
    pub by_dim: [Forced; 3],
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
    /// The world's tickets, each dimension from its own folder. A file Flint wrote before
    /// at `<world>/data/minecraft/chunk_tickets.dat` is the overworld's.
    pub fn load(world: &Path) -> ForcedLevels {
        let by_dim = Dim::ALL.map(|d| {
            let path = d.folder(world).join("data/minecraft/chunk_tickets.dat");
            let old = world.join("data/minecraft/chunk_tickets.dat");
            if d == Dim::Overworld && !path.exists() && old.exists() {
                let mut f = Forced::load(&old);
                f.path = path;
                f.dirty = true;
                return f;
            }
            Forced::load(&path)
        });
        ForcedLevels { by_dim, active: Dim::Overworld.index() }
    }

    pub fn save(&mut self) {
        for f in &mut self.by_dim {
            f.save();
        }
    }

    /// Whether dimension `d` has forced chunks.
    pub fn any_in(&self, d: Dim) -> bool {
        !self.by_dim[d.index()].chunks.is_empty()
    }
}

impl Forced {
    fn load(path: &Path) -> Forced {
        let mut f = Forced { chunks: BTreeSet::new(), other: Vec::new(), path: path.to_path_buf(), dirty: false };
        let Ok(root) = crate::world::read_gzip_nbt(&f.path) else { return f };
        for t in root.compound("data").and_then(|d| d.list("tickets")).unwrap_or(&[]) {
            let Tag::Compound(c) = t else { continue };
            let forced = c.str("type").map(|s| s.strip_prefix("minecraft:").unwrap_or(s)) == Some("forced");
            match (forced, c.get("chunk_pos")) {
                (true, Some(Tag::IntArray(p))) if p.len() == 2 => {
                    f.chunks.insert((p[0], p[1]));
                }
                _ => f.other.push(t.clone()),
            }
        }
        f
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
        self.dirty |= changed;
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
    /// Whether a chunk is force loaded (it then ticks without a player nearby).
    pub(in crate::game::sim) fn chunk_forced(&self, cp: ChunkPos) -> bool {
        !self.cmd.forced.chunks.is_empty() && self.cmd.forced.chunks.contains(&(cp.x, cp.z))
    }

    /// Keep force-loaded chunks loaded (generating them if needed, without waiting).
    /// Whether any chunk of any dimension is force loaded (they stay loaded with nobody
    /// online).
    pub(in crate::game::sim) fn has_forced_chunks(&self) -> bool {
        self.cmd.forced.by_dim.iter().any(|f| !f.chunks.is_empty())
    }

    pub(in crate::game::sim) fn keep_forced_loaded(&self) {
        for &(x, z) in &self.cmd.forced.chunks {
            self.world.load_if_ready(ChunkPos { x, z });
        }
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
