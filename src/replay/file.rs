//! Recordings on the disk: `replays/<name>.flintreplay`.
//!
//! A file is a row of parts, each packed by itself and only ever added at the end: whatever stops
//! the server, all but the last seconds can still be watched. First comes the head (what, when,
//! by which version), then for every few seconds
//! - the land: chunks as region files have them, the first time anybody recorded comes near,
//!   and what changed in them since;
//! - the play: everyone and everything that is there as these seconds begin, then what players
//!   were told, tick by tick.
//!
//! So whoever wants to go to some point reads all of the land up to there, and of the play only
//! the part it is in.

use super::codec::Bytes;
use super::pack::{Reader, Writer};
use crate::game::Event;
use crate::nbt::Compound;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 8] = b"FLINTREP";
/// Goes up when older versions could make nothing of the file.
const FORMAT: u8 = 1;
/// kind, first tick, ticks, size, size packed
const PART: usize = 1 + 4 * 4;
/// More than this is no part of ours.
const LARGEST: u32 = 512 << 20;

pub const ENDING: &str = "flintreplay";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Head = 1,
    Land = 2,
    Play = 3,
    End = 4,
}

impl Kind {
    fn of(n: u8) -> Option<Kind> {
        [Kind::Head, Kind::Land, Kind::Play, Kind::End].into_iter().find(|k| *k as u8 == n)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Head {
    /// The version of the game it was recorded with, and of its data.
    pub minecraft: String,
    pub data_version: i32,
    /// In milliseconds since 1970.
    pub began: u64,
    /// Everyone who was there, or these.
    #[serde(default)]
    pub of: Vec<String>,
    /// The blocks and kinds of entities of that version in order, with how many states each block
    /// has: the numbers in the file go by them.
    #[serde(default)]
    pub blocks: Vec<(String, u16)>,
    #[serde(default)]
    pub entities: Vec<String>,
}

/// What a finished recording says of itself.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct End {
    pub ticks: u32,
    #[serde(default)]
    pub players: Vec<String>,
}

/// One thing in a part of the land, in the order it was.
#[derive(Serialize, Deserialize, Debug)]
pub enum Land {
    /// A dimension comes into it (its number is how many were before): what it is called, and
    /// its dimension type.
    Dim { key: String, kind: String },
    /// A chunk as it is in tick `t`.
    Chunk { t: u32, dim: u8, x: i32, z: i32, nbt: Bytes },
    Block { t: u32, dim: u8, at: [i32; 3], state: u16, layer: bool },
    BlockEntity { t: u32, dim: u8, at: [i32; 3], state: u16, ty: String, data: Compound },
}

/// One thing in a part of the play.
#[derive(Serialize, Deserialize, Debug)]
pub enum Play {
    /// What follows happened in this tick.
    Tick(u32),
    /// What follows happened in this dimension.
    In(u8),
    /// Those who are recorded, by their ids: whom to look at first.
    Of(Vec<i32>),
    /// All that is there was told: from here on it is what happened.
    Begun,
    Event(Event),
    /// A line in the chat.
    Said(crate::text::Text),
}

fn bad(m: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, m.into())
}

fn json<T: for<'a> Deserialize<'a>>(b: &[u8]) -> io::Result<T> {
    serde_json::from_slice(b).map_err(|e| bad(e.to_string()))
}

/// A recording being made.
pub struct Out {
    file: File,
    pub size: u64,
}

impl Out {
    pub fn create(path: &Path, head: &Head) -> io::Result<Out> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut file = File::options().write(true).create_new(true).open(path)?;
        file.write_all(MAGIC)?;
        file.write_all(&[FORMAT])?;
        let mut out = Out { file, size: MAGIC.len() as u64 + 1 };
        out.put(Kind::Head, 0, 0, &serde_json::to_vec(head)?)?;
        Ok(out)
    }

    pub fn put(&mut self, kind: Kind, first: u32, ticks: u32, data: &[u8]) -> io::Result<()> {
        let mut b = vec![0; PART];
        let mut z = flate2::write::ZlibEncoder::new(&mut b, flate2::Compression::new(6));
        z.write_all(data)?;
        z.finish()?;
        let packed = (b.len() - PART) as u32;
        b[0] = kind as u8;
        for (i, n) in [first, ticks, data.len() as u32, packed].into_iter().enumerate() {
            b[1 + i * 4..5 + i * 4].copy_from_slice(&n.to_le_bytes());
        }
        self.file.write_all(&b)?;
        self.size += b.len() as u64;
        Ok(())
    }

    pub fn end(&mut self, end: &End) -> io::Result<()> {
        self.put(Kind::End, end.ticks, 0, &serde_json::to_vec(end)?)?;
        self.file.sync_data()
    }
}

/// Where a part is.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub kind: Kind,
    pub first: u32,
    pub ticks: u32,
    at: u64,
    size: u32,
    packed: u32,
}

/// A recording to be watched.
pub struct In {
    file: File,
    pub path: PathBuf,
    pub head: Head,
    pub parts: Vec<Part>,
    pub size: u64,
}

impl In {
    pub fn open(path: &Path) -> io::Result<In> {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        let mut start = [0; 9];
        file.read_exact(&mut start).map_err(|_| bad("this is no recording"))?;
        if &start[..8] != MAGIC {
            return Err(bad("this is no recording"));
        }
        if start[8] > FORMAT {
            return Err(bad("a newer version of Flint made this recording"));
        }
        let mut parts = Vec::new();
        let mut at = start.len() as u64;
        // (The last part may be cut off, or still be on its way.)
        while at + PART as u64 <= size {
            let mut b = [0; PART];
            file.seek(SeekFrom::Start(at))?;
            file.read_exact(&mut b)?;
            let n = |i: usize| u32::from_le_bytes(b[1 + i * 4..5 + i * 4].try_into().expect("four bytes"));
            let (first, ticks, len, packed) = (n(0), n(1), n(2), n(3));
            let at_data = at + PART as u64;
            at = at_data + packed as u64;
            if at > size || len > LARGEST {
                break;
            }
            // (A kind of a later version: passed over.)
            if let Some(kind) = Kind::of(b[0]) {
                parts.push(Part { kind, first, ticks, at: at_data, size: len, packed });
            }
        }
        let mut r = In { file, path: path.to_path_buf(), head: Head { minecraft: String::new(), data_version: 0, began: 0, of: vec![], blocks: vec![], entities: vec![] }, parts, size };
        let head = r.parts.first().copied().filter(|p| p.kind == Kind::Head).ok_or_else(|| bad("this recording has no beginning"))?;
        r.head = json(&r.read(&head)?)?;
        Ok(r)
    }

    pub fn read(&mut self, p: &Part) -> io::Result<Vec<u8>> {
        self.file.seek(SeekFrom::Start(p.at))?;
        let mut packed = vec![0; p.packed as usize];
        self.file.read_exact(&mut packed)?;
        let mut out = Vec::with_capacity(p.size as usize);
        flate2::read::ZlibDecoder::new(&packed[..]).take(p.size as u64).read_to_end(&mut out)?;
        if out.len() != p.size as usize { Err(bad("a part of the recording is broken")) } else { Ok(out) }
    }

    /// How long it is.
    pub fn ticks(&self) -> u32 {
        self.parts.iter().filter(|p| p.kind == Kind::Play).map(|p| p.first.saturating_add(p.ticks)).max().unwrap_or(0)
    }

    /// What it says at its end. None: it is still being made, or the server was stopped.
    pub fn end(&mut self) -> Option<End> {
        let p = self.parts.last().copied().filter(|p| p.kind == Kind::End)?;
        json(&self.read(&p).ok()?).ok()
    }
}

/// Everything in a part, in order. What this version cannot read is left out.
pub fn each<T: serde::de::DeserializeOwned>(part: &[u8], mut f: impl FnMut(T)) -> usize {
    let mut r = Reader::new(part);
    let mut lost = 0;
    while !r.b.is_empty() {
        match r.take::<T>() {
            Ok(t) => f(t),
            Err(_) => lost += 1,
        }
    }
    lost
}

/// Something for a part. (Nothing the game makes is refused; if it ever were, it is missing.)
pub fn put<T: Serialize>(w: &mut Writer, t: &T) {
    let len = w.out.len();
    if let Err(e) = w.put(t) {
        debug_assert!(false, "a recording cannot hold this: {e}");
        w.out.truncate(len);
    }
}
