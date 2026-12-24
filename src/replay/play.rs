//! The reading side: a thread for each recording that is watched. It puts the land where the
//! game finds it as a world like any other, lists what changed in it, and reads the play part by
//! part, a little ahead of whoever watches.

use super::file::{In, Kind, Land, Part as Where, Play, each};
use super::stage::{set_apart, sound};
use super::pack::{Known, name};
use crate::game::Event;
use crate::nbt::{Compound, Tag};
use crate::text::Text;
use crate::world::chunk::Chunk;
use crate::world::dim::Dim;
use crate::world::region::RegionStore;
use crate::world::{ChunkPos, made};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

/// A block that changed. What was there before is noted as it is changed, to go back.
pub struct Change {
    pub t: u32,
    pub dim: u8,
    pub at: [i32; 3],
    pub state: u16,
    /// Bedrock's second layer changes too (`Event::BlockChanged`).
    pub layer: bool,
    /// What the block says or holds now; None: this is about the block itself.
    pub data: Option<Box<Data>>,
    pub was: Option<Box<Was>>,
}

pub struct Data {
    pub ty: Known,
    pub nbt: Arc<Compound>,
}

pub struct Was {
    pub state: u16,
    pub data: Option<Compound>,
}

pub struct Note {
    pub t: u32,
    /// None: it is about no dimension.
    pub dim: Option<u8>,
    pub what: What,
}

pub enum What {
    Event(Arc<Event>),
    Said(Text),
}

/// A few seconds of the play.
pub struct Part {
    /// All there is as they begin.
    pub start: Vec<Note>,
    /// Who is recorded.
    pub of: Vec<i32>,
    pub notes: Vec<Note>,
}

/// What of a recording is there as long as it is watched.
pub struct Script {
    /// The name and the dimension type of each dimension.
    pub dims: Vec<(String, String)>,
    pub changes: Vec<Change>,
    /// First tick and length of each part of the play.
    pub parts: Vec<(u32, u32)>,
    pub ticks: u32,
}

pub enum Answer {
    Ready(Box<Script>),
    Part(usize, Box<Part>),
    Failed(String),
}

/// The name of the world that dimension `i` is shown in.
pub fn world_of(show: u32, i: usize) -> String {
    format!("{WORLDS}{show}_{i}")
}

/// What the names of all such worlds begin with.
pub const WORLDS: &str = "flint:replay_";

pub struct Loader {
    ask: mpsc::Sender<usize>,
    answers: mpsc::Receiver<Answer>,
}

impl Loader {
    /// Read the recording for show number `show`; the land goes into `world`'s folder.
    pub fn start(path: PathBuf, world: PathBuf, show: u32) -> io::Result<Loader> {
        let (ask, asked) = mpsc::channel::<usize>();
        let (tx, answers) = mpsc::channel();
        std::thread::Builder::new().name("replay-loader".into()).spawn(move || {
            let mut file = match In::open(&path).and_then(|mut f| Ok((read(&mut f, &world, show)?, f))) {
                Ok((script, f)) => {
                    let _ = tx.send(Answer::Ready(Box::new(script)));
                    f
                }
                Err(e) => return drop(tx.send(Answer::Failed(e.to_string()))),
            };
            let parts: Vec<Where> = file.parts.iter().copied().filter(|p| p.kind == Kind::Play).collect();
            while let Ok(i) = asked.recv() {
                let part = parts.get(i).ok_or_else(|| io::Error::other("no such part")).and_then(|p| file.read(p));
                let answer = part.map_or_else(|e| Answer::Failed(e.to_string()), |b| Answer::Part(i, Box::new(part_of(&b))));
                if tx.send(answer).is_err() {
                    return;
                }
            }
        })?;
        Ok(Loader { ask, answers })
    }

    pub fn ask(&self, part: usize) {
        let _ = self.ask.send(part);
    }

    pub fn answer(&self) -> Option<Answer> {
        match self.answers.try_recv() {
            Ok(a) => Some(a),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Answer::Failed("the recording cannot be read".into())),
        }
    }
}

/// The blocks and entities this version knows, as a recording's head lists them.
pub fn tables() -> (Vec<(String, u16)>, Vec<String>) {
    let blocks = crate::data::blocks::registry().blocks.iter().map(|b| (b.name.to_string(), b.state_count())).collect();
    let entities = crate::game::mob::types_gen::TYPES.iter().map(|t| t.name.to_string()).collect();
    (blocks, entities)
}

fn read(f: &mut In, world: &Path, show: u32) -> io::Result<Script> {
    // The numbers of blocks and entities are other ones in each version of the game.
    // (A plugin's blocks come after the game's own.)
    let (blocks, entities) = tables();
    if !blocks.starts_with(&std::mem::take(&mut f.head.blocks)) || !entities.starts_with(&std::mem::take(&mut f.head.entities)) {
        return Err(io::Error::other(format!("it was recorded with Minecraft {}, and only a server of that version can show it", f.head.minecraft)));
    }
    let mut land = Lands { world, show, dims: Vec::new(), changes: Vec::new() };
    let mut trouble = None;
    for p in f.parts.clone().iter().filter(|p| p.kind == Kind::Land) {
        each(&f.read(p)?, |l: Land| {
            if let Err(e) = land.take(l) {
                trouble.get_or_insert(e);
            }
        });
    }
    if let Some(e) = trouble {
        return Err(e);
    }
    for d in &mut land.dims {
        d.store.flush()?;
    }
    let parts: Vec<(u32, u32)> = f.parts.iter().filter(|p| p.kind == Kind::Play).map(|p| (p.first, p.ticks)).collect();
    if parts.is_empty() || land.dims.is_empty() {
        return Err(io::Error::other("there is nothing in it"));
    }
    let dims = land.dims.into_iter().map(|d| (d.key, d.kind)).collect();
    Ok(Script { dims, changes: land.changes, parts, ticks: f.ticks() })
}

struct Lands<'a> {
    world: &'a Path,
    show: u32,
    dims: Vec<LandOf>,
    changes: Vec<Change>,
}

struct LandOf {
    key: String,
    kind: String,
    store: RegionStore,
    /// The chunks written down so far, with the changes in them.
    chunks: HashMap<ChunkPos, Vec<u32>>,
}

impl Lands<'_> {
    fn take(&mut self, l: Land) -> io::Result<()> {
        let states = crate::data::blocks::registry().state_count();
        match l {
            Land::Dim { key, kind } => {
                let store = RegionStore::new(made::folder(self.world, &world_of(self.show, self.dims.len())).join("region"));
                self.dims.push(LandOf { key, kind, store, chunks: HashMap::new() });
            }
            Land::Chunk { t, dim, x, z, nbt } => {
                let Some(d) = self.dims.get_mut(dim as usize) else { return Ok(()) };
                let at = ChunkPos { x, z };
                if d.chunks.contains_key(&at) {
                    return self.once_more(t, dim, at, &nbt.0);
                }
                d.store.write(x, z, &nbt.0)?;
                d.chunks.insert(at, Vec::new());
            }
            Land::Block { t, dim, at, state, layer } if (state as usize) < states => self.change(Change { t, dim, at, state, layer, data: None, was: None }),
            Land::BlockEntity { t, dim, at, state, ty, data } if (state as usize) < states => {
                self.change(Change { t, dim, at, state, layer: false, data: Some(Box::new(Data { ty: name(&ty), nbt: Arc::new(data) })), was: None })
            }
            Land::Block { .. } | Land::BlockEntity { .. } => {}
        }
        Ok(())
    }

    fn change(&mut self, c: Change) {
        let at = ChunkPos::of_block(c.at[0], c.at[2]);
        let Some(list) = self.dims.get_mut(c.dim as usize).and_then(|d| d.chunks.get_mut(&at)) else { return };
        list.push(self.changes.len() as u32);
        self.changes.push(c);
    }

    /// A chunk that was written down before is once more, since nobody recorded was near for a
    /// while: what is another block now has changed at this moment.
    fn once_more(&mut self, t: u32, dim: u8, at: ChunkPos, nbt: &[u8]) -> io::Result<()> {
        let d = &mut self.dims[dim as usize];
        // (How high up there are blocks is that dimension's, or the overworld's.)
        let level = Dim::from_key(&d.key).unwrap_or(Dim::Overworld);
        let chunk = |b: &[u8]| -> io::Result<Chunk> {
            let c = crate::nbt::read_root(b).map_err(|e| io::Error::other(e.to_string()))?;
            Chunk::read_nbt(&c, level).map_err(io::Error::other)
        };
        let Some(first) = d.store.read(at.x, at.z)? else { return Ok(()) };
        let (first, now) = (chunk(&first)?, chunk(nbt)?);
        let mut since: HashMap<[i32; 3], u16> = HashMap::new();
        let mut said: HashMap<[i32; 3], Arc<Compound>> = HashMap::new();
        for c in d.chunks[&at].iter().map(|&i| &self.changes[i as usize]) {
            match &c.data {
                Some(data) => drop(said.insert(c.at, data.nbt.clone())),
                None => {
                    since.insert(c.at, c.state);
                    said.remove(&c.at);
                }
            }
        }
        let low = level.min_y();
        let mut new = Vec::new();
        for (s, sec) in now.sections.iter().enumerate() {
            let before = &first.sections[s];
            for i in 0..4096usize {
                let (x, y, z) = (i as i32 & 15, (s as i32) << 4 | i as i32 >> 8, i as i32 >> 4 & 15);
                let p = [at.x * 16 + x, y + low, at.z * 16 + z];
                let state = sec.blocks.get(i);
                let was = if since.is_empty() { before.blocks.get(i) } else { since.get(&p).copied().unwrap_or_else(|| before.blocks.get(i)) };
                if was != state {
                    new.push(Change { t, dim, at: p, state, layer: true, data: None, was: None });
                }
            }
        }
        for c in now.block_entities.values() {
            let n = |k: &str| c.get(k).and_then(Tag::as_i64).map(|v| v as i32);
            let (Some(x), Some(y), Some(z)) = (n("x"), n("y"), n("z")) else { continue };
            let p = [x, y, z];
            let same = match said.get(&p) {
                Some(s) => alike(s, c),
                None => first.block_entities.values().any(|f| f == c),
            };
            let Some(ty) = c.get("id").and_then(Tag::as_str) else { continue };
            if !same && level.contains_y(y) {
                let state = now.get(x & 15, y - low, z & 15);
                let ty = name(ty.trim_start_matches("minecraft:"));
                new.push(Change { t, dim, at: p, state, layer: false, data: Some(Box::new(Data { ty, nbt: Arc::new(c.clone()) })), was: None });
            }
        }
        new.into_iter().for_each(|c| self.change(c));
        Ok(())
    }
}

/// The same data, but for where it says that it is.
fn alike(a: &Compound, b: &Compound) -> bool {
    let rest = |c: &Compound| -> Vec<(String, Tag)> { c.0.iter().filter(|(k, _)| !matches!(k.as_str(), "id" | "x" | "y" | "z")).cloned().collect() };
    rest(a) == rest(b)
}

fn part_of(b: &[u8]) -> Part {
    let mut part = Part { start: Vec::new(), of: Vec::new(), notes: Vec::new() };
    let (mut t, mut dim, mut begun) = (0, 0, false);
    each(b, |p: Play| {
        let note = match p {
            Play::Tick(n) => return t = n,
            Play::In(d) => return dim = d,
            Play::Of(ids) => return part.of = ids.into_iter().map(super::stage::apart).collect(),
            Play::Begun => return begun = true,
            Play::Said(text) => Note { t, dim: None, what: What::Said(text) },
            Play::Event(mut ev) => {
                // (What is in a file may be anybody's: only what the game itself could say.)
                set_apart(&mut ev);
                if !sound(&ev) {
                    return;
                }
                let everywhere = matches!(ev, Event::Time(_) | Event::Weather(_));
                Note { t, dim: (!everywhere).then_some(dim), what: What::Event(Arc::new(ev)) }
            }
        };
        if begun { part.notes.push(note) } else { part.start.push(note) }
    });
    part
}
