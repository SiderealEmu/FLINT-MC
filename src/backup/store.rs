//! Where a world's backups are: a folder of its own with one small file per backup
//! (`000012.backup`) and what is in them in `data/`.
//!
//! A data file is written once, from front to back, and never changed: records of
//! `[length u32][crc32 u32][kind u8][...]`. Each backup writes only what has changed since the
//! last one and points into older files for the rest, so every backup is a whole one and none
//! costs more than what is new in it. A `.backup` file comes last, so a backup that was cut
//! short is not there at all. Its first line says what a list of backups needs to say.

use crate::net::deflate::with_deflater;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// The form of the files; a backup of a later one is not touched.
pub const FORMAT: u32 = 1;

const DATA: &str = "data";
const LOCK: &str = "backups.lock";
/// The backup the world was last taken back to, if there was none since.
const BASE: &str = "restored";

pub fn bad(m: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, m.into())
}

/// A record: which data file it is in, where, and how long it is (without the 8 bytes before it).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct Ptr {
    pub file: u32,
    pub at: u64,
    pub len: u32,
}

impl Serialize for Ptr {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        (self.file, self.at, self.len).serialize(s)
    }
}

impl<'a> Deserialize<'a> for Ptr {
    fn deserialize<D: serde::Deserializer<'a>>(d: D) -> Result<Self, D::Error> {
        <(u32, u64, u32)>::deserialize(d).map(|(file, at, len)| Ptr { file, at, len })
    }
}

/// What a list of backups says of one.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Head {
    pub format: u32,
    pub number: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The moment it shows, in seconds since 1970.
    pub at: u64,
    pub why: Why,
    /// Who asked for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    pub flint: String,
    /// The game version of its chunks (`DataVersion`).
    pub data_version: i32,
    pub world: String,
    /// The size of all that is in it, and of what was new.
    pub bytes: u64,
    pub new_bytes: u64,
    pub chunks: u64,
    pub new_chunks: u64,
    pub files: u64,
    /// Chunks whose saved form was broken already.
    #[serde(default)]
    pub broken: u64,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// Somebody asked for it: it stays until somebody deletes it.
    Asked,
    /// It was time for one.
    Timer,
    /// The world was about to be taken back to another one.
    Restore,
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Body {
    /// Folders of region files, relative to the world's, with `/`.
    pub dirs: Vec<String>,
    pub regions: Vec<Region>,
    pub files: Vec<Entry>,
    /// How many bytes of each data file it needs.
    pub uses: BTreeMap<u32, u64>,
}

/// A region file.
#[derive(Serialize, Deserialize, Clone)]
pub struct Region {
    /// Which of `dirs` it is in.
    pub dir: u32,
    pub x: i32,
    pub z: i32,
    /// `region::Table::print` of the file, if that is all there was of it (else 0).
    pub print: u64,
    /// A `Table`.
    pub table: Ptr,
}

/// Any other file.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Entry {
    pub path: String,
    pub len: u64,
    /// When it was written, in nanoseconds since 1970.
    pub time: u64,
    pub parts: Vec<Ptr>,
}

/// The chunks of a region in a backup.
pub type Table = BTreeMap<u16, Chunk>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Chunk {
    /// When it was written, as the region file says (0: it was not saved yet, and came from
    /// the game's memory).
    pub time: u32,
    pub at: Ptr,
}

fn put_table(t: &Table) -> Vec<u8> {
    // (Column by column, which packs far better.)
    let mut out = Vec::with_capacity(t.len() * 22);
    t.keys().for_each(|i| out.extend_from_slice(&i.to_le_bytes()));
    t.values().for_each(|c| out.extend_from_slice(&c.time.to_le_bytes()));
    t.values().for_each(|c| out.extend_from_slice(&c.at.file.to_le_bytes()));
    t.values().for_each(|c| out.extend_from_slice(&c.at.len.to_le_bytes()));
    t.values().for_each(|c| out.extend_from_slice(&c.at.at.to_le_bytes()));
    out
}

fn get_table(b: &[u8]) -> Option<Table> {
    let n = b.len() / 22;
    let int = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    (b.len() == n * 22).then(|| {
        (0..n)
            .map(|i| {
                let at = u64::from_le_bytes(b[n * 14 + i * 8..n * 14 + i * 8 + 8].try_into().unwrap());
                let ptr = Ptr { file: int(n * 6 + i * 4), at, len: int(n * 10 + i * 4) };
                (u16::from_le_bytes([b[i * 2], b[i * 2 + 1]]), Chunk { time: int(n * 2 + i * 4), at: ptr })
            })
            .collect()
    })
}

/// How the contents of a record are kept: as they are, or packed.
const PLAIN: u8 = 0;
const PACKED: u8 = 1;
/// A chunk, with the region file's kind of compression added.
const CHUNK: u8 = 16;

fn packed(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    with_deflater(4, |d| d.zlib(data, &mut out));
    out
}

fn unpacked(data: &[u8]) -> io::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len() * 4);
    flate2::read::ZlibDecoder::new(data).read_to_end(&mut out)?;
    Ok(out)
}

fn put_file(to: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = to.with_extension("new");
    let mut f = File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, to)
}

/// Which backup the next one is compared with (None: the last).
pub fn set_base(dir: &Path, n: Option<u32>) -> io::Result<()> {
    match n {
        Some(n) => put_file(&dir.join(BASE), n.to_string().as_bytes()),
        None => std::fs::remove_file(dir.join(BASE)).or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) }),
    }
}

/// The backup the world was last taken back to, if there was none since, and when that was (in
/// nanoseconds, which tells one time from another).
pub fn restored(dir: &Path) -> Option<(u32, u64)> {
    let file = dir.join(BASE);
    let n = std::fs::read_to_string(&file).ok()?.trim().parse().ok()?;
    let at = std::fs::metadata(&file).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((n, at.as_nanos() as u64))
}

/// The folder of a world's backups.
pub struct Place {
    pub dir: PathBuf,
    /// Two at a time would write into each other's files.
    _lock: File,
}

impl Place {
    pub fn open(dir: &Path) -> io::Result<Place> {
        std::fs::create_dir_all(dir.join(DATA))?;
        let lock = File::options().create(true).write(true).truncate(false).open(dir.join(LOCK))?;
        if lock.try_lock().is_err() {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, format!("another server is using the backups in {}", dir.display())));
        }
        Ok(Place { dir: dir.to_path_buf(), _lock: lock })
    }

    /// The backups there are, the oldest first. (Files nobody can read are left alone.)
    pub fn list(dir: &Path) -> Vec<Head> {
        let mut all: Vec<Head> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|f| f.path().extension().is_some_and(|e| e == "backup"))
            .filter_map(|f| {
                let read = File::open(f.path()).and_then(|f| {
                    let mut line = String::new();
                    io::BufRead::read_line(&mut io::BufReader::new(f), &mut line)?;
                    Ok(serde_json::from_str::<Head>(&line)?)
                });
                read.inspect_err(|e| log::warn!("The backup {} cannot be read: {e}", f.path().display())).ok()
            })
            .collect();
        all.sort_by_key(|h| h.number);
        all
    }

    fn file(dir: &Path, n: u32) -> PathBuf {
        dir.join(format!("{n:06}.backup"))
    }

    pub fn read(dir: &Path, n: u32) -> io::Result<(Head, Body)> {
        let all = std::fs::read(Self::file(dir, n))?;
        let end = all.iter().position(|&b| b == b'\n').ok_or_else(|| bad("the backup's file is cut short"))?;
        let head: Head = serde_json::from_slice(&all[..end])?;
        if head.format > FORMAT {
            return Err(bad("a newer Flint made this backup"));
        }
        Ok((head, serde_json::from_slice(&unpacked(&all[end + 1..])?)?))
    }

    /// Write a backup's own file, or another version of it.
    pub fn write(&self, head: &Head, body: &Body) -> io::Result<()> {
        let mut all = serde_json::to_vec(head)?;
        all.push(b'\n');
        all.extend(packed(&serde_json::to_vec(body)?));
        put_file(&Self::file(&self.dir, head.number), &all)
    }

    pub fn remove(&self, n: u32) -> io::Result<()> {
        std::fs::remove_file(Self::file(&self.dir, n))
    }

    /// The backup the next one is compared with.
    pub fn base(&self) -> Option<(Head, Body)> {
        let restored = restored(&self.dir).map(|r| r.0);
        let last = || Self::list(&self.dir).last().map(|h| h.number);
        restored.and_then(|n| Self::read(&self.dir, n).ok()).or_else(|| Self::read(&self.dir, last()?).inspect_err(|e| log::warn!("The last backup cannot be read, so the next one is made without it: {e}")).ok())
    }

    pub fn set_base(&self, n: Option<u32>) -> io::Result<()> {
        set_base(&self.dir, n)
    }

    fn data(dir: &Path, n: u32) -> PathBuf {
        dir.join(DATA).join(format!("{n}.data"))
    }

    /// The data files there are, with their sizes.
    pub fn data_files(dir: &Path) -> BTreeMap<u32, u64> {
        let files = std::fs::read_dir(dir.join(DATA)).into_iter().flatten().flatten();
        files.filter_map(|f| Some((f.file_name().to_str()?.strip_suffix(".data")?.parse().ok()?, f.metadata().ok()?.len()))).collect()
    }

    pub fn delete_data(&self, n: u32) -> io::Result<()> {
        std::fs::remove_file(Self::data(&self.dir, n))
    }

    /// Begin a new data file.
    pub fn begin(&self) -> io::Result<Writer> {
        let n = Self::data_files(&self.dir).keys().last().map_or(1, |n| n + 1);
        let path = Self::data(&self.dir, n);
        let file = File::options().write(true).create_new(true).open(&path)?;
        Ok(Writer { file: Some(BufWriter::with_capacity(1 << 18, file)), n, at: 0, path })
    }
}

/// A data file being written. Dropped before `finish`, it is deleted.
pub struct Writer {
    file: Option<BufWriter<File>>,
    pub n: u32,
    /// How much is in it.
    pub at: u64,
    path: PathBuf,
}

impl Writer {
    fn put(&mut self, kind: u8, data: &[u8]) -> io::Result<Ptr> {
        let len = u32::try_from(data.len() + 1).map_err(|_| bad("more than 4 GB in one piece"))?;
        let mut crc = flate2::Crc::new();
        crc.update(&[kind]);
        crc.update(data);
        let f = self.file.as_mut().expect("a file that is not finished");
        f.write_all(&len.to_le_bytes())?;
        f.write_all(&crc.sum().to_le_bytes())?;
        f.write_all(&[kind])?;
        f.write_all(data)?;
        let ptr = Ptr { file: self.n, at: self.at, len };
        self.at += 8 + len as u64;
        Ok(ptr)
    }

    /// A chunk the way a region file has it.
    pub fn chunk(&mut self, raw: &crate::world::region::Raw) -> io::Result<Ptr> {
        let (kind, data) = raw.parts();
        self.put(CHUNK + kind, data)
    }

    pub fn table(&mut self, t: &Table) -> io::Result<Ptr> {
        self.put(PACKED, &packed(&put_table(t)))
    }

    /// A part of a file, packed if that makes it smaller.
    pub fn part(&mut self, data: &[u8]) -> io::Result<Ptr> {
        let small = packed(data);
        if small.len() < data.len() { self.put(PACKED, &small) } else { self.put(PLAIN, data) }
    }

    /// A record of another file, as it is.
    pub fn copy(&mut self, from: &mut Reader, at: Ptr) -> io::Result<Ptr> {
        let (kind, data) = from.record(at)?;
        self.put(kind, &data[1..])
    }

    /// All of it is on the disk.
    pub fn finish(mut self) -> io::Result<()> {
        let mut f = self.file.take().expect("a file that is not finished").into_inner().map_err(|e| e.into_error())?;
        let done = f.flush().and_then(|()| f.sync_all());
        drop(f);
        if done.is_err() {
            let _ = std::fs::remove_file(&self.path);
        }
        done
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        if let Some(f) = self.file.take() {
            // (What waits in it need not be written any more.)
            drop(f.into_parts().0);
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Reads records.
pub struct Reader {
    dir: PathBuf,
    open: HashMap<u32, File>,
}

impl Reader {
    pub fn new(dir: &Path) -> Reader {
        Reader { dir: dir.to_path_buf(), open: HashMap::new() }
    }

    /// A record's kind, and all of it (the first byte is the kind).
    fn record(&mut self, p: Ptr) -> io::Result<(u8, Vec<u8>)> {
        if !self.open.contains_key(&p.file) {
            if self.open.len() >= 64 {
                self.open.clear();
            }
            let path = Place::data(&self.dir, p.file);
            let f = File::open(&path).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
            self.open.insert(p.file, f);
        }
        let f = self.open.get_mut(&p.file).expect("just opened");
        f.seek(SeekFrom::Start(p.at))?;
        let mut head = [0u8; 8];
        f.read_exact(&mut head)?;
        let broken = || bad(format!("the backup's data file {} is damaged at {}", p.file, p.at));
        if head[..4] != p.len.to_le_bytes() || p.len == 0 {
            return Err(broken());
        }
        let mut data = vec![0u8; p.len as usize];
        f.read_exact(&mut data)?;
        let mut crc = flate2::Crc::new();
        crc.update(&data);
        if head[4..] != crc.sum().to_le_bytes() {
            return Err(broken());
        }
        Ok((data[0], data))
    }

    pub fn chunk(&mut self, p: Ptr) -> io::Result<crate::world::region::Raw> {
        let (kind, data) = self.record(p)?;
        let kind = kind.checked_sub(CHUNK).ok_or_else(|| bad("a chunk was expected in the backup"))?;
        Ok(crate::world::region::Raw::of(kind, data, 1))
    }

    pub fn part(&mut self, p: Ptr) -> io::Result<Vec<u8>> {
        match self.record(p)? {
            (PLAIN, mut data) => {
                data.remove(0);
                Ok(data)
            }
            (PACKED, data) => unpacked(&data[1..]),
            _ => Err(bad("a part of a file was expected in the backup")),
        }
    }

    pub fn table(&mut self, p: Ptr) -> io::Result<Table> {
        get_table(&self.part(p)?).ok_or_else(|| bad("a table of chunks in the backup is damaged"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::region::Raw;

    #[test]
    fn records_and_backups() {
        let dir = std::env::temp_dir().join(format!("flint-backup-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let place = Place::open(&dir).unwrap();
        assert!(Place::open(&dir).is_err(), "one at a time");
        let mut w = place.begin().unwrap();
        let chunk = w.chunk(&Raw::pack(b"a chunk").unwrap()).unwrap();
        let part = w.part(&[7; 5000]).unwrap();
        let tiny = w.part(b"x").unwrap();
        let table: Table = [(3, Chunk { time: 9, at: chunk }), (1023, Chunk { time: u32::MAX, at: Ptr { file: 1, at: u64::MAX, len: 5 } })].into();
        let t = w.table(&table).unwrap();
        assert!(part.len < 100);
        w.finish().unwrap();
        // One that is given up is gone.
        let mut lost = place.begin().unwrap();
        lost.part(b"lost").unwrap();
        assert_eq!(lost.n, 2);
        drop(lost);
        assert_eq!(Place::data_files(&dir).keys().copied().collect::<Vec<_>>(), [1]);
        let mut r = Reader::new(&dir);
        assert_eq!(r.chunk(chunk).unwrap().unpack().unwrap(), b"a chunk");
        assert_eq!(r.part(part).unwrap(), [7; 5000]);
        assert_eq!(r.part(tiny).unwrap(), b"x");
        assert_eq!(r.table(t).unwrap(), table);
        assert!(r.chunk(part).is_err() && r.part(Ptr { at: 1, ..part }).is_err());
        let head = Head { format: FORMAT, number: 1, name: Some("before the wedding".into()), at: 5, why: Why::Asked, by: None, flint: "1".into(), data_version: 1, world: "world".into(), bytes: 1, new_bytes: 1, chunks: 1, new_chunks: 1, files: 0, broken: 0 };
        let body = Body { dirs: vec!["region".into()], regions: vec![Region { dir: 0, x: -1, z: 2, print: u64::MAX, table: t }], ..Default::default() };
        place.write(&head, &body).unwrap();
        place.write(&Head { number: 2, name: None, ..head.clone() }, &body).unwrap();
        assert_eq!(Place::list(&dir).iter().map(|h| h.number).collect::<Vec<_>>(), [1, 2]);
        let (h, b) = Place::read(&dir, 1).unwrap();
        assert_eq!((h.name.as_deref(), b.regions[0].table, b.regions[0].print), (Some("before the wedding"), t, u64::MAX));
        assert_eq!(place.base().unwrap().0.number, 2);
        place.set_base(Some(1)).unwrap();
        assert_eq!(place.base().unwrap().0.number, 1);
        place.set_base(None).unwrap();
        place.set_base(None).unwrap();
        assert_eq!(place.base().unwrap().0.number, 2);
        // A byte that changed on the disk is noticed.
        drop(r);
        let file = Place::data(&dir, 1);
        let mut all = std::fs::read(&file).unwrap();
        all[chunk.at as usize + 12] ^= 1;
        std::fs::write(&file, all).unwrap();
        let mut r = Reader::new(&dir);
        assert!(r.chunk(chunk).is_err());
        assert!(r.part(part).is_ok());
        drop(place);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
