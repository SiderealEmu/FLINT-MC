//! What a journal is made of, and the form it has on the disk.
//!
//! It is a row of pieces, each with its length. The names in one are those of the pieces before it
//! (`replay::pack`), until one that begins anew.

use crate::game::ToGame;
use crate::nbt::Compound;
use crate::replay::codec::Bytes;
use crate::replay::pack::{Error, Reader, Writer};
use crate::world::dim::Dim;
use crate::world::sites::Site;
use serde::{Deserialize, Serialize};

/// What a journal begins with: its form. Another number for every change that matters.
pub const MAGIC: &[u8; 8] = b"FLINTJ01";

/// The names start anew after so much. (Each new text is remembered: what players say is among it.)
const FRESH_AFTER: usize = 1 << 16;

/// What a turn is.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum What {
    /// The game begins: all that is done before the first tick.
    Start,
    /// A message, which comes right after this.
    Mail,
    /// Whoever waits for land to join looks again.
    Door,
    /// The land around those players whose turn it is, is looked after.
    Keep(u64, u64),
    /// Plugins do something while the game sleeps.
    Bell,
    Tick { sprint: bool },
}

/// A chunk as it came into the game.
#[derive(Serialize, Deserialize, Debug)]
pub enum Land {
    /// The one all chunks of a superflat world are like.
    Template,
    /// Past the edge of the world.
    Nothing,
    /// As a region file has it. `dirty`: it was not saved like this yet.
    Chunk { kind: u8, data: Bytes, dirty: bool },
}

/// What was saved of a chunk's entities and points of interest.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Saved {
    pub at: (i32, i32),
    pub entities: Vec<Compound>,
    pub poi: Option<Compound>,
}

/// One thing after another. `M`: a message (borrowed when it is written).
#[derive(Serialize, Deserialize, Debug)]
pub enum Entry<M = ToGame> {
    /// Which Flint wrote this, where the dice stood, and what the game was told of itself.
    Head { version: String, dice: u64, settings: Box<Head> },
    /// A file as it was at the beginning: `world/` and where it is in the world's folder, or
    /// `server/` and the name of a list beside it. (The land is not among them: it comes when it is
    /// asked for.)
    File { path: String, data: Bytes },
    /// A turn begins. What follows up to its `End` belongs to it.
    Turn { now: u64, wall: i64, flags: u8, what: What },
    Mail(M),
    /// A message that is not for a journal (somebody asks for a backup).
    Passed,
    /// Chunks that were let go of before the turn,
    Left { dim: Dim, all: Vec<(i32, i32)> },
    /// and one that came in.
    Came { dim: Dim, x: i32, z: i32, land: Land },
    /// A chunk that the game itself got in the middle of the turn. `late`: it was asked for before in
    /// the same turn, and was not there.
    Found { dim: Dim, x: i32, z: i32, land: Land, late: bool },
    /// The structures that reach into a chunk (`world::sites`). It can come before a turn as well.
    Sites { dim: Dim, x: i32, z: i32, all: Vec<Site> },
    /// What came from the entity files of a folder, the `n`th time somebody looked in this turn.
    Mobs { of: String, n: u32, all: Vec<Saved> },
    /// What something came to that depends on others (`journal::outside`, `journal::told`).
    Outside(serde_json::Value),
    /// The turn is over. `check`: the tick, and a number for all that was looked at then.
    End { check: Option<(u64, u64)> },
}

impl<M> Entry<M> {
    /// What it is, in a few words.
    pub fn what(&self) -> String {
        match self {
            Entry::Head { .. } | Entry::File { .. } => "something for its beginning".into(),
            Entry::Turn { what, .. } => format!("the turn {what:?}"),
            Entry::Mail(_) | Entry::Passed => "a message".into(),
            Entry::Left { dim, all } => format!("{} chunks that left {}", all.len(), dim.key()),
            Entry::Came { dim, x, z, .. } => format!("the chunk {x} {z} that came to {}", dim.key()),
            Entry::Found { dim, x, z, land, late } => format!("the chunk {x} {z} that was fetched in {}{}{}", dim.key(), if *late { ", late" } else { "" }, if matches!(land, Land::Nothing) { ", nothing" } else { "" }),
            Entry::Sites { dim, x, z, all } => format!("{} structures of the chunk {x} {z} in {}", all.len(), dim.key()),
            Entry::Mobs { of, n, all } => format!("mobs of {} chunks in {of} ({n})", all.len()),
            Entry::Outside(v) => format!("an answer: {v}"),
            Entry::End { check } => format!("the end of a turn ({check:?})"),
        }
    }
}

/// What the game was told of itself that is not in the settings any more once its world is there.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct Head {
    /// The owner's settings, without secrets.
    pub settings: String,
    /// What was chosen for the machine, or by how the server was started.
    pub view_distance: u32,
    pub far_view: u32,
    pub difficulty: String,
    pub demo: bool,
    /// The world was made by this start: the data packs it begins with, and whether it gets a chest.
    pub initial_packs: Option<(Vec<String>, Vec<String>)>,
    pub bonus_chest: bool,
    pub first_entity_id: i32,
    pub first_tick: u64,
}

/// A journal as it is written.
pub struct Book {
    w: Writer,
    fresh: bool,
    sink: super::Sink,
}

impl Book {
    pub fn new(mut sink: super::Sink) -> Book {
        sink(MAGIC.to_vec());
        Book { w: Writer::exact(), fresh: true, sink }
    }

    pub fn put<M: Serialize>(&mut self, e: &Entry<M>) {
        // (It writes into memory, and everything in an entry can be written.)
        if let Err(e) = self.w.put(e) {
            log::error!("the journal has a hole: {e}");
        }
    }

    /// Hand on what was written so far.
    pub fn send(&mut self) {
        if self.w.out.is_empty() {
            return;
        }
        let mut piece = Vec::with_capacity(self.w.out.len() + 5);
        piece.push(self.fresh as u8);
        piece.extend((self.w.out.len() as u32).to_le_bytes());
        piece.append(&mut self.w.out);
        (self.sink)(piece);
        self.fresh = self.w.knows() > FRESH_AFTER;
        if self.fresh {
            self.w = Writer::exact();
        }
    }
}

impl Book {
    /// That was all.
    pub fn finish(&mut self) {
        self.send();
        (self.sink)(Vec::new());
    }
}

/// A journal as it is read: piece by piece, so that one that ends in the middle is good up to there.
pub struct Log<'a> {
    left: &'a [u8],
    r: Reader<'a>,
}

impl<'a> Log<'a> {
    pub fn new(all: &'a [u8]) -> Result<Log<'a>, String> {
        let left = all.strip_prefix(MAGIC).ok_or("this is no journal that this version of Flint can read")?;
        Ok(Log { left, r: Reader::new(&[]) })
    }

    /// The next entry. None: that was all.
    pub fn next(&mut self) -> Option<Result<Entry, Error>> {
        while self.r.b.is_empty() {
            let (head, rest) = self.left.split_first_chunk::<5>()?;
            let len = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
            let (piece, rest) = rest.split_at_checked(len)?;
            self.left = rest;
            if head[0] != 0 {
                self.r = Reader::new(piece);
            } else {
                self.r.b = piece;
            }
        }
        Some(self.r.take())
    }
}
