//! Anvil region files (`r.X.Z.mca`): 32x32 chunks, 4 KiB sectors, compressed NBT.
//!
//! Compatible with vanilla: reads gzip (1), zlib (2), uncompressed (3) and LZ4 (4, the
//! block stream of lz4-java that vanilla uses); external `.mcc` files for oversized chunks
//! are supported. Writes zlib like vanilla's default, or what `configure` picked (vanilla
//! region-file-compression and sync-chunk-writes).

use flate2::read::GzDecoder;
use crate::cluster::keeper::Keeper as _;
use crate::memory::slim;
use crate::net::deflate::{with_deflater, with_inflater};
use flate2::{FlushDecompress, Status};
use parking_lot::Mutex;
use std::collections::{BTreeMap, HashMap};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

const SECTOR: u64 = 4096;
const EXTERNAL: u8 = 0x80;

/// How new chunk data is compressed (`RegionFileVersion.getSelected`): 2 deflate, 3 none,
/// 4 LZ4. Set once at startup by `configure`.
static WRITE_KIND: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);
/// What is saved is on the disk before a region file's header names it, and the header before
/// room of older chunks is used again (vanilla opens region files with DSYNC when
/// sync-chunk-writes is on). Without it the order is the same, but the system may keep another
/// one when the power fails.
static SYNC_WRITES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Vanilla `RegionFileVersion.configure` for server.properties' region-file-compression
/// ("deflate", "lz4" or "none"; anything else keeps deflate and is logged), and
/// sync-chunk-writes.
pub fn configure(compression: &str, sync_writes: bool) {
    use std::sync::atomic::Ordering;
    let kind = match compression {
        "deflate" => 2,
        "none" => 3,
        "lz4" => 4,
        other => {
            log::error!("Invalid `region-file-compression` value `{other}` in flint.toml. Please use one of: deflate, lz4, none");
            2
        }
    };
    WRITE_KIND.store(kind, Ordering::Relaxed);
    SYNC_WRITES.store(sync_writes, Ordering::Relaxed);
}

// lz4-java's `LZ4BlockOutputStream` / `LZ4BlockInputStream` (what vanilla's version 4 wraps):
// blocks of at most 64 KiB, each "LZ4Block", a token (method | level), the compressed and
// original lengths and an XXH32 checksum (seed 0x9747b28c, top 4 bits cleared), all little
// endian; an empty raw block ends the stream.
const LZ4_MAGIC: &[u8; 8] = b"LZ4Block";
const LZ4_BLOCK: usize = 1 << 16;
const LZ4_RAW: u8 = 0x10;
const LZ4_COMPRESSED: u8 = 0x20;
/// `compressionLevel` of a 64 KiB block size: 32 - numberOfLeadingZeros(65535) - 10.
const LZ4_LEVEL: u8 = 6;
const LZ4_SEED: u32 = 0x9747_b28c;

/// XXH32 (as lz4-java's `StreamingXXHash32`).
fn xxh32(data: &[u8], seed: u32) -> u32 {
    const P1: u32 = 0x9E37_79B1;
    const P2: u32 = 0x85EB_CA77;
    const P3: u32 = 0xC2B2_AE3D;
    const P4: u32 = 0x27D4_EB2F;
    const P5: u32 = 0x1656_67B1;
    let lane = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let round = |v: u32, l: u32| v.wrapping_add(l.wrapping_mul(P2)).rotate_left(13).wrapping_mul(P1);
    let mut rest = data;
    let mut h = if data.len() >= 16 {
        let mut v = [seed.wrapping_add(P1).wrapping_add(P2), seed.wrapping_add(P2), seed, seed.wrapping_sub(P1)];
        while rest.len() >= 16 {
            for (i, v) in v.iter_mut().enumerate() {
                *v = round(*v, lane(&rest[i * 4..]));
            }
            rest = &rest[16..];
        }
        v[0].rotate_left(1).wrapping_add(v[1].rotate_left(7)).wrapping_add(v[2].rotate_left(12)).wrapping_add(v[3].rotate_left(18))
    } else {
        seed.wrapping_add(P5)
    };
    h = h.wrapping_add(data.len() as u32);
    while rest.len() >= 4 {
        h = h.wrapping_add(lane(rest).wrapping_mul(P3)).rotate_left(17).wrapping_mul(P4);
        rest = &rest[4..];
    }
    for &b in rest {
        h = h.wrapping_add((b as u32).wrapping_mul(P5)).rotate_left(11).wrapping_mul(P1);
    }
    h ^= h >> 15;
    h = h.wrapping_mul(P2);
    h ^= h >> 13;
    h = h.wrapping_mul(P3);
    h ^ (h >> 16)
}

fn lz4_checksum(data: &[u8]) -> u32 {
    xxh32(data, LZ4_SEED) & 0x0FFF_FFFF
}

fn lz4_block_header(out: &mut Vec<u8>, token: u8, compressed: usize, original: usize, check: u32) {
    out.extend_from_slice(LZ4_MAGIC);
    out.push(token);
    out.extend_from_slice(&(compressed as u32).to_le_bytes());
    out.extend_from_slice(&(original as u32).to_le_bytes());
    out.extend_from_slice(&check.to_le_bytes());
}

/// `LZ4BlockOutputStream` over all of `data`, finished.
fn lz4_stream(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 2 + 64);
    for block in data.chunks(LZ4_BLOCK) {
        let packed = lz4_flex::block::compress(block);
        let check = lz4_checksum(block);
        if packed.len() >= block.len() {
            lz4_block_header(&mut out, LZ4_RAW | LZ4_LEVEL, block.len(), block.len(), check);
            out.extend_from_slice(block);
        } else {
            lz4_block_header(&mut out, LZ4_COMPRESSED | LZ4_LEVEL, packed.len(), block.len(), check);
            out.extend_from_slice(&packed);
        }
    }
    lz4_block_header(&mut out, LZ4_RAW | LZ4_LEVEL, 0, 0, 0);
    out
}

/// `LZ4BlockInputStream` to its end (an empty block or the end of the data).
fn lz4_unstream(mut data: &[u8]) -> io::Result<Vec<u8>> {
    let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, format!("LZ4 chunk: {m}"));
    let mut out = Vec::with_capacity(data.len() * 3);
    while data.len() >= 21 {
        if &data[..8] != LZ4_MAGIC {
            return Err(bad("stream is corrupted"));
        }
        let token = data[8];
        let le = |i: usize| u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]) as usize;
        let (compressed, original, check) = (le(9), le(13), le(17) as u32);
        let level = (token & 0x0F) as u32 + 10;
        if original > 1 << level || compressed > data.len() - 21 || (original == 0) != (compressed == 0) {
            return Err(bad("stream is corrupted"));
        }
        if original == 0 {
            break;
        }
        let body = &data[21..21 + compressed];
        let block = match token & 0xF0 {
            LZ4_RAW if compressed == original => body.to_vec(),
            LZ4_COMPRESSED => lz4_flex::block::decompress(body, original).map_err(|e| bad(&e.to_string()))?,
            _ => return Err(bad("stream is corrupted")),
        };
        if block.len() != original || lz4_checksum(&block) != check {
            return Err(bad("stream is corrupted"));
        }
        out.extend_from_slice(&block);
        data = &data[21 + compressed..];
    }
    Ok(out)
}

pub struct RegionFile {
    path: PathBuf,
    file: File,
    /// (sector offset, sector count) per chunk index.
    locations: [(u32, u8); 1024],
    timestamps: [u32; 1024],
    used: Vec<bool>,
    /// The chunks written since `commit`, by their index.
    begun: BTreeMap<usize, Begun>,
    /// `SYNC_WRITES`, for this file.
    sync: bool,
    /// Something was written without waiting for the disk.
    loose: bool,
    /// How often in a row `forget_idle` found that nobody had used it.
    still: u32,
}

/// A chunk that the file has, but not yet its header.
struct Begun {
    x: i32,
    z: i32,
    /// Where the header says it is.
    old: (u32, u8),
    /// It is in a file of its own.
    large: bool,
}

/// So many sectors of old chunks may wait for a `commit` before there is one by itself (1 MB):
/// until then nothing new goes there, and the file grows.
const WAITING: usize = 256;

impl Drop for RegionFile {
    fn drop(&mut self) {
        if let Err(e) = self.commit() {
            log::error!("saving {} failed: {e}", self.path.display());
        }
    }
}

impl RegionFile {
    pub fn open(path: &Path, create: bool) -> io::Result<Self> {
        let mut file = OpenOptions::new().read(true).write(true).create(create).truncate(false).open(path)?;
        let len = file.metadata()?.len();
        let mut header = vec![0u8; 8192];
        if len >= 8192 {
            file.read_exact(&mut header)?;
        } else {
            file.set_len(8192)?;
            file.seek(SeekFrom::Start(0))?;
            file.write_all(&header)?;
        }
        let mut locations = [(0u32, 0u8); 1024];
        let mut timestamps = [0u32; 1024];
        let sectors = (len.max(8192).div_ceil(SECTOR)) as usize;
        let mut used = vec![false; sectors.max(2)];
        used[0] = true;
        used[1] = true;
        for i in 0..1024 {
            let v = u32::from_be_bytes(header[i * 4..i * 4 + 4].try_into().unwrap());
            let (off, cnt) = (v >> 8, (v & 0xff) as u8);
            timestamps[i] = u32::from_be_bytes(header[4096 + i * 4..4096 + i * 4 + 4].try_into().unwrap());
            if v != 0 && (off < 2 || off as usize + cnt as usize > used.len()) {
                log::error!("{}: the file ends before its chunk {} {}, which is lost", path.display(), i % 32, i / 32);
            }
            if off >= 2 && cnt > 0 && (off as usize + cnt as usize) <= used.len() {
                locations[i] = (off, cnt);
                for s in off as usize..off as usize + cnt as usize {
                    used[s] = true;
                }
            }
        }
        Ok(Self { path: path.to_path_buf(), file, locations, timestamps, used, begun: BTreeMap::new(), sync: SYNC_WRITES.load(std::sync::atomic::Ordering::Relaxed), loose: false, still: 0 })
    }

    fn index(x: i32, z: i32) -> usize {
        ((x & 31) + (z & 31) * 32) as usize
    }

    /// What the file has of a chunk, if present.
    pub fn read(&mut self, x: i32, z: i32) -> io::Result<Option<Raw>> {
        let (off, cnt) = self.locations[Self::index(x, z)];
        if off == 0 || cnt == 0 {
            return Ok(None);
        }
        self.file.seek(SeekFrom::Start(off as u64 * SECTOR))?;
        let mut buf = vec![0u8; cnt as usize * SECTOR as usize];
        self.file.read_exact(&mut buf)?;
        let len = u32::from_be_bytes(buf[0..4].try_into().unwrap()) as usize;
        if len == 0 || len > buf.len() - 4 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "bad chunk length"));
        }
        let kind = buf[4];
        Ok(Some(if kind & EXTERNAL != 0 {
            Raw { kind: kind & !EXTERNAL, data: std::fs::read(self.external_path(x, z))?, from: 0 }
        } else {
            buf.truncate(4 + len);
            Raw { kind, data: buf, from: 5 }
        }))
    }

    fn external_path(&self, x: i32, z: i32) -> PathBuf {
        self.path.with_file_name(format!("c.{x}.{z}.mcc"))
    }

    fn mark(&mut self, (start, count): (u32, u8), used: bool) {
        for s in start as usize..start as usize + count as usize {
            if s >= 2 && s < self.used.len() {
                self.used[s] = used;
            }
        }
    }

    /// Store a chunk (`Raw::pack`). It goes beside the one that is there, which the file's header
    /// names until `commit`: whenever the server is killed or the power fails, the file has
    /// either the one or the other, whole.
    pub fn write(&mut self, x: i32, z: i32, raw: Raw) -> io::Result<()> {
        let Raw { kind, mut data, from } = raw;
        data.drain(..from);
        let idx = Self::index(x, z);
        let needed = (data.len() + 5).div_ceil(SECTOR as usize);
        let large = needed > 255;
        let (payload, kind) = if large {
            // (Always on the disk at once: `sync` knows nothing of it, and it is rare.)
            crate::files::put(&self.external_path(x, z), &data, true)?;
            (Vec::new(), kind | EXTERNAL)
        } else {
            (data, kind)
        };
        let count = (payload.len() + 5).div_ceil(SECTOR as usize).max(1);
        // first fit
        let mut start = None;
        let mut run = 0;
        for (i, u) in self.used.iter().enumerate() {
            if *u {
                run = 0;
            } else {
                run += 1;
                if run == count {
                    start = Some(i + 1 - count);
                    break;
                }
            }
        }
        let start = match start {
            Some(s) => s,
            None => {
                // append (reuse a free tail if there is one)
                let mut s = self.used.len();
                while s > 2 && !self.used[s - 1] {
                    s -= 1;
                }
                self.used.resize(s + count, false);
                s
            }
        };
        let mut sector = Vec::with_capacity(count * SECTOR as usize);
        sector.extend_from_slice(&((payload.len() + 1) as u32).to_be_bytes());
        sector.push(kind);
        sector.extend_from_slice(&payload);
        sector.resize(count * SECTOR as usize, 0);
        self.file.seek(SeekFrom::Start(start as u64 * SECTOR))?;
        self.file.write_all(&sector)?;
        let (new, old) = ((start as u32, count as u8), self.locations[idx]);
        self.mark(new, true);
        self.locations[idx] = new;
        // (Always another one than before, also twice in a second: that is how a backup knows
        // what has changed since the last one.)
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(0);
        self.timestamps[idx] = now.max(self.timestamps[idx].wrapping_add(1));
        // (Written twice since the last `commit`: the header never knew of the one between.)
        let old = match self.begun.get(&idx).map(|b| b.old) {
            Some(first) => {
                self.mark(old, false);
                first
            }
            None => old,
        };
        self.begun.insert(idx, Begun { x, z, old, large });
        if self.begun.values().map(|b| b.old.1 as usize).sum::<usize>() >= WAITING {
            self.commit()?;
        }
        Ok(())
    }

    /// Have the header name the chunks written since the last time, once they are on the disk,
    /// and let go of those before them.
    pub(super) fn commit(&mut self) -> io::Result<()> {
        if self.begun.is_empty() {
            return Ok(());
        }
        if self.sync {
            self.file.sync_data()?;
        }
        // (When it was written first: a chunk whose time is newer than itself only goes into the
        // next backup once more.)
        for &i in self.begun.keys() {
            self.file.seek(SeekFrom::Start(SECTOR + i as u64 * 4))?;
            self.file.write_all(&self.timestamps[i].to_be_bytes())?;
        }
        for &i in self.begun.keys() {
            let (at, n) = self.locations[i];
            self.file.seek(SeekFrom::Start(i as u64 * 4))?;
            self.file.write_all(&(at << 8 | n as u32).to_be_bytes())?;
        }
        if self.sync {
            self.file.sync_data()?;
        } else {
            self.loose = true;
        }
        for (_, b) in std::mem::take(&mut self.begun) {
            self.mark(b.old, false);
            if !b.large {
                // (It may have been before.)
                let _ = std::fs::remove_file(self.external_path(b.x, b.z));
            }
        }
        Ok(())
    }

    /// All that was written is on the disk.
    pub fn sync(&mut self) -> io::Result<()> {
        self.commit()?;
        if std::mem::take(&mut self.loose) {
            self.file.sync_data()?;
        }
        Ok(())
    }

    /// The chunks it has, row by row, and when each was written.
    pub(super) fn held(&self) -> Vec<(i32, i32, u32)> {
        let name = self.path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let Some((rx, rz)) = RegionStore::named(name).filter(|(x, z)| x.abs() <= 60_000 && z.abs() <= 60_000) else { return Vec::new() };
        (0..1024).filter(|&i| self.locations[i as usize].1 > 0).map(|i| (rx * 32 + i % 32, rz * 32 + i / 32, self.timestamps[i as usize])).collect()
    }

    /// When each chunk was written, None where there is none.
    fn table(&self) -> Table {
        let mut t = Table { written: [None; 1024], print: 0 };
        let mut all = [0u8; 8192];
        for i in 0..1024 {
            let ((at, n), time) = (self.locations[i], self.timestamps[i]);
            if at != 0 && n != 0 {
                t.written[i] = Some(time);
                all[i * 8..i * 8 + 4].copy_from_slice(&((at << 8) | n as u32).to_be_bytes());
                all[i * 8 + 4..i * 8 + 8].copy_from_slice(&time.to_be_bytes());
            }
        }
        t.print = ((xxh32(&all, 0) as u64) << 32) | xxh32(&all, LZ4_SEED) as u64;
        t
    }

    /// Make a region file out of nothing: each chunk with the time it was written at.
    pub fn make(path: &Path, chunks: impl Iterator<Item = io::Result<(i32, i32, u32, Raw)>>) -> io::Result<Table> {
        let mut file = RegionFile::open(path, true)?;
        // (Nobody knows of the file before all of it is there.)
        file.sync = false;
        for c in chunks {
            let (x, z, time, raw) = c?;
            file.write(x, z, raw)?;
            file.timestamps[Self::index(x, z)] = time;
        }
        file.commit()?;
        let times: Vec<u8> = file.timestamps.iter().flat_map(|t| t.to_be_bytes()).collect();
        file.file.seek(SeekFrom::Start(4096))?;
        file.file.write_all(&times)?;
        file.file.sync_all()?;
        Ok(file.table())
    }
}

/// What the first two sectors of a region file say.
#[derive(Clone)]
pub struct Table {
    /// When each chunk was written (row by row), None where there is none.
    pub written: [Option<u32>; 1024],
    /// Another one after every change.
    pub print: u64,
}

/// What is kept of a store's files as they were at one moment, while a backup reads them at
/// its leisure and the game goes on writing.
#[derive(Default)]
struct Frozen {
    /// The regions somebody has written in since: how they were, and what was written over.
    /// (None: it could not be read.)
    was: HashMap<(i32, i32), (Table, HashMap<usize, Option<Raw>>)>,
    /// Those that have been read already: nothing of them is kept any more.
    read: std::collections::HashSet<(i32, i32)>,
}

/// A chunk as a region file has it.
#[derive(Clone)]
pub struct Raw {
    kind: u8,
    data: Vec<u8>,
    /// Where in `data` it starts.
    from: usize,
}

impl PartialEq for Raw {
    fn eq(&self, other: &Raw) -> bool {
        self.kind == other.kind && self.data[self.from..] == other.data[other.from..]
    }
}

impl Raw {
    /// A chunk's uncompressed NBT bytes the way they are to be stored.
    pub fn pack(nbt: &[u8]) -> io::Result<Self> {
        let kind = WRITE_KIND.load(std::sync::atomic::Ordering::Relaxed);
        let data = match kind {
            3 => nbt.to_vec(),
            4 => lz4_stream(nbt),
            _ => {
                let mut out = Vec::new();
                with_deflater(4, |d| d.zlib(nbt, &mut out));
                out
            }
        };
        Ok(Self { kind, data, from: 0 })
    }

    /// The same as quickly as it goes, whatever the files have (`crate::journal`).
    pub fn quick(nbt: &[u8]) -> Raw {
        Raw { kind: 4, data: lz4_stream(nbt), from: 0 }
    }

    /// How it is compressed, and the bytes.
    pub fn parts(&self) -> (u8, &[u8]) {
        (self.kind, &self.data[self.from..])
    }

    /// Of `parts`: `data` from `from` on.
    pub fn of(kind: u8, data: Vec<u8>, from: usize) -> Raw {
        Raw { kind, data, from }
    }

    /// How many bytes it takes.
    pub fn len(&self) -> usize {
        self.data.len() - self.from
    }

    /// The NBT bytes.
    pub fn unpack(self) -> io::Result<Vec<u8>> {
        let data = &self.data[self.from..];
        match self.kind {
            1 => {
                let mut out = Vec::with_capacity(data.len() * 4);
                GzDecoder::new(data).read_to_end(&mut out)?;
                Ok(out)
            }
            2 => inflate(data),
            3 => Ok(data.to_vec()),
            4 => lz4_unstream(data),
            _ => Err(io::Error::new(io::ErrorKind::InvalidData, "unknown chunk compression")),
        }
    }
}

/// A whole zlib stream, unpacked in one go.
fn inflate(data: &[u8]) -> io::Result<Vec<u8>> {
    with_inflater(true, |z| {
        let mut out = Vec::with_capacity((data.len() * 12).max(1 << 12));
        loop {
            let (read, had) = (z.total_in() as usize, out.len());
            match z.decompress_vec(&data[read..], &mut out, FlushDecompress::Finish)? {
                Status::StreamEnd => return Ok(out),
                _ if out.len() == out.capacity() => out.reserve(out.len()),
                _ if z.total_in() as usize == read && out.len() == had => {
                    return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the chunk ends too early"));
                }
                _ => {}
            }
        }
    })
}

/// Tells `f` the version each chunk of a region file was saved by (`DataVersion`; -1 where none
/// is noted), and of those that can't be read, None.
pub fn versions(path: &Path, f: &mut dyn FnMut(Option<i32>)) {
    let Ok(mut file) = RegionFile::open(path, false) else { return f(None) };
    // (What is too large for the file is beside it, under the chunk's own name.)
    let at = path.file_name().and_then(|n| n.to_str()).map(|n| n.split('.').skip(1).filter_map(|n| n.parse().ok()).collect::<Vec<i32>>());
    let (rx, rz) = at.filter(|a| a.len() == 2).map_or((0, 0), |a| (a[0].wrapping_mul(32), a[1].wrapping_mul(32)));
    for i in 0..1024 {
        let raw = match file.read(rx.wrapping_add(i % 32), rz.wrapping_add(i / 32)) {
            Ok(None) => continue,
            Ok(Some(raw)) => raw,
            Err(_) => {
                f(None);
                continue;
            }
        };
        let mut version = -1;
        let read = raw.unpack().ok().and_then(|bytes| {
            let through = crate::nbt::read_root_with(&bytes, |r, name, t| {
                if (name, t) != (b"DataVersion", 3) {
                    return r.skip(t);
                }
                if let crate::nbt::Tag::Int(v) = r.payload(t)? {
                    version = v;
                }
                Err(crate::nbt::NbtError("enough read"))
            });
            (through.is_ok() || version >= 0).then_some(version)
        });
        f(read);
    }
}

/// Open region files of one dimension directory (`.../region`).
pub struct RegionStore {
    dir: PathBuf,
    open: HashMap<(i32, i32), Box<RegionFile>>,
    /// The dimension is gone: nothing is read or written any more.
    closed: bool,
    frozen: Option<Box<Frozen>>,
    /// What is written now is newer than the moment another machine is being told of (`cluster::shelf`).
    late: bool,
    /// The files are another machine's, and this is where they are there.
    there: Option<(Arc<dyn crate::cluster::depot::Depot>, String)>,
}

/// The stores that are open, by their folders: whoever needs the files of one gets the same.
static STORES: Mutex<BTreeMap<PathBuf, Weak<Mutex<RegionStore>>>> = Mutex::new(BTreeMap::new());

/// To be called every few seconds: the files nobody has read or written for a while are closed.
/// (Each takes 14 KB to know where its chunks are.)
pub fn forget_idle() {
    let all: Vec<_> = STORES.lock().values().filter_map(|s| s.upgrade()).collect();
    // (One that is busy is in use.)
    all.iter().filter_map(|s| s.try_lock()).for_each(|mut s| s.forget_idle());
}

/// So many calls of `forget_idle` without a use, and the files are closed: a minute.
const STILL: u32 = 12;

impl RegionStore {
    fn forget_idle(&mut self) {
        self.open.retain(|_, r| {
            r.still += 1;
            // (What cannot be written now is tried again.)
            r.still <= STILL || r.sync().inspect_err(|e| log::error!("saving {} failed: {e}", r.path.display())).is_err()
        });
        slim(&mut self.open);
    }

    pub fn new(dir: PathBuf) -> Self {
        Self { there: crate::cluster::depot::of(&dir), dir, open: HashMap::new(), closed: false, frozen: None, late: false }
    }

    /// The store of a folder, the same for everybody who has one of it.
    pub fn shared(dir: &Path) -> Arc<Mutex<RegionStore>> {
        let mut all = STORES.lock();
        // (One that was closed is of a dimension that is gone; another may be there now.)
        if let Some(s) = all.get(dir).and_then(|s| s.upgrade()).filter(|s| !s.lock().closed) {
            return s;
        }
        all.retain(|_, s| s.strong_count() > 0);
        let new = Arc::new(Mutex::new(RegionStore::new(dir.to_path_buf())));
        all.insert(dir.to_path_buf(), Arc::downgrade(&new));
        new
    }

    /// Close the files of all stores in a world's folder. (They are opened again when somebody
    /// needs one.)
    pub fn let_go(world: &Path) {
        let all: Vec<_> = STORES.lock().iter().filter(|(dir, _)| dir.starts_with(world)).filter_map(|(_, s)| s.upgrade()).collect();
        all.iter().for_each(|s| s.lock().open.clear());
    }

    /// From now on until `thaw`, `frozen_table` and `frozen_chunk` tell how everything is right
    /// now, whatever is written meanwhile.
    pub fn freeze(&mut self) {
        self.frozen = Some(Default::default());
    }

    pub fn thaw(&mut self) {
        self.frozen = None;
    }

    /// From now on what is written is newer than the moment, or (false) that one is over.
    pub fn is_late(&mut self, is: bool) {
        self.late = is;
    }

    pub fn is_frozen(&self) -> bool {
        self.frozen.is_some()
    }

    /// `f` with a region's file, which need not stay open for it.
    fn glance<T>(&mut self, (rx, rz): (i32, i32), f: impl FnOnce(Option<&mut RegionFile>) -> io::Result<T>) -> io::Result<T> {
        if let Some(r) = self.open.get_mut(&(rx, rz)) {
            return f(Some(r));
        }
        let path = self.dir.join(format!("r.{rx}.{rz}.mca"));
        if self.closed || !path.exists() {
            return f(None);
        }
        f(Some(&mut RegionFile::open(&path, false)?))
    }

    /// What a region's file had in it when the store was frozen; None if there was none.
    pub fn frozen_table(&mut self, region: (i32, i32)) -> io::Result<Option<Table>> {
        if let Some((t, _)) = self.frozen.as_ref().and_then(|f| f.was.get(&region)) {
            return Ok((t.print != 0).then(|| t.clone()));
        }
        self.glance(region, |r| Ok(r.map(|r| r.table())))
    }

    /// These chunks (by their places in the region) as they were when the store was frozen, one
    /// after the other, until `f` says it is enough for now.
    pub fn frozen_chunks(&mut self, region: (i32, i32), of: &[u16], f: &mut dyn FnMut(u16, io::Result<Option<Raw>>) -> bool) -> io::Result<()> {
        let was = self.frozen.as_mut().and_then(|f| f.was.get_mut(&region).map(|w| std::mem::take(&mut w.1))).unwrap_or_default();
        let read = self.glance(region, |mut r| {
            for &i in of {
                let raw = match (was.get(&(i as usize)), &mut r) {
                    (Some(raw), _) => raw.clone().map(Some).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "the chunk cannot be read")),
                    (None, Some(r)) => r.read((region.0 << 5) + i as i32 % 32, (region.1 << 5) + i as i32 / 32),
                    _ => Ok(None),
                };
                if !f(i, raw) {
                    break;
                }
            }
            Ok(())
        });
        if let Some(w) = self.frozen.as_mut().and_then(|f| f.was.get_mut(&region)) {
            w.1 = was;
        }
        read
    }

    /// This region has been read: what is written in it from now on need not be kept.
    pub fn frozen_done(&mut self, region: (i32, i32)) {
        if let Some(f) = &mut self.frozen {
            f.was.remove(&region);
            f.read.insert(region);
        }
    }

    /// A chunk is about to be written over: keep what is there, if somebody still needs it.
    fn keep(&mut self, cx: i32, cz: i32) -> io::Result<()> {
        let (region, i) = ((cx >> 5, cz >> 5), RegionFile::index(cx, cz));
        let Some(f) = &self.frozen else { return Ok(()) };
        if f.read.contains(&region) || f.was.get(&region).is_some_and(|w| w.1.contains_key(&i) || w.0.written[i].is_none()) {
            return Ok(());
        }
        let known = f.was.contains_key(&region);
        let (table, raw) = self.glance(region, |r| {
            let Some(r) = r else { return Ok((Some(Table { written: [None; 1024], print: 0 }), None)) };
            let table = (!known).then(|| r.table());
            Ok((table, r.read(cx, cz).ok().flatten()))
        })?;
        let Some(f) = &mut self.frozen else { return Ok(()) };
        let was = f.was.entry(region).or_insert_with(|| (table.unwrap_or(Table { written: [None; 1024], print: 0 }), HashMap::new()));
        if was.0.written[i].is_some() {
            was.1.insert(i, raw);
        }
        Ok(())
    }

    /// The dimension's files are about to be deleted: no more of them from here on. What is
    /// written now goes nowhere.
    pub fn close(&mut self) {
        self.open.clear();
        self.closed = true;
    }

    pub fn closed(&self) -> bool {
        self.closed
    }

    fn region(&mut self, cx: i32, cz: i32, create: bool) -> io::Result<Option<&mut RegionFile>> {
        if self.closed {
            return Ok(None);
        }
        let key = (cx >> 5, cz >> 5);
        if !self.open.contains_key(&key) {
            let path = self.dir.join(format!("r.{}.{}.mca", key.0, key.1));
            if !create && !path.exists() {
                return Ok(None);
            }
            if create {
                std::fs::create_dir_all(&self.dir)?;
            }
            if self.open.len() >= crate::open_files::for_one_store() {
                self.open.clear(); // keep the fd count bounded
            }
            self.open.insert(key, Box::new(RegionFile::open(&path, create)?));
        }
        Ok(self.open.get_mut(&key).map(|r| {
            r.still = 0;
            &mut **r
        }))
    }

    /// Copy a region's file into another folder. (Nobody writes in it meanwhile: that would
    /// take this store.)
    pub fn copy(&mut self, (rx, rz): (i32, i32), to: &Path) -> io::Result<()> {
        if let Some(r) = self.open.get_mut(&(rx, rz)) {
            r.commit()?;
        }
        let name = format!("r.{rx}.{rz}.mca");
        std::fs::create_dir_all(to)?;
        std::fs::copy(self.dir.join(&name), to.join(&name)).map(drop)
    }

    /// The region a file of this name is of.
    pub fn named(n: &str) -> Option<(i32, i32)> {
        let mut it = n.strip_prefix("r.")?.strip_suffix(".mca")?.split('.');
        let at = (it.next()?.parse().ok()?, it.next()?.parse().ok()?);
        it.next().is_none().then_some(at)
    }

    /// The regions with a file here, sorted.
    pub fn regions(&self) -> Vec<(i32, i32)> {
        let mut v: Vec<(i32, i32)> =
            std::fs::read_dir(&self.dir).into_iter().flatten().filter_map(|e| Self::named(&e.ok()?.file_name().to_string_lossy())).collect();
        v.sort();
        v
    }

    /// The chunks in region (rx, rz)'s file, row by row.
    pub fn chunks(&mut self, rx: i32, rz: i32) -> Vec<(i32, i32)> {
        // Beyond this a chunk's coordinates leave the world (and i32).
        if rx.abs() > 60_000 || rz.abs() > 60_000 {
            return Vec::new();
        }
        match self.region(rx << 5, rz << 5, false) {
            Ok(Some(r)) => (0..1024).filter(|&i| r.locations[i as usize].1 > 0).map(|i| (rx * 32 + i % 32, rz * 32 + i / 32)).collect(),
            _ => Vec::new(),
        }
    }

    /// Whether there is anything of a chunk.
    pub fn has(&mut self, cx: i32, cz: i32) -> bool {
        if self.there.is_some() {
            return matches!(self.read_raw(cx, cz), Ok(Some(_)));
        }
        matches!(self.region(cx, cz, false), Ok(Some(r)) if r.locations[RegionFile::index(cx, cz)].0 != 0)
    }

    /// Uncompressed NBT bytes of a chunk, if present.
    pub fn read(&mut self, cx: i32, cz: i32) -> io::Result<Option<Vec<u8>>> {
        self.read_raw(cx, cz)?.map(Raw::unpack).transpose()
    }

    /// A chunk as the file has it, if present: whoever holds the store's lock can let go of it
    /// before unpacking, which takes far longer than the reading.
    pub fn read_raw(&mut self, cx: i32, cz: i32) -> io::Result<Option<Raw>> {
        if let Some((d, folder)) = self.there.as_ref().filter(|_| !self.closed) {
            return d.chunk(folder, cx, cz);
        }
        match self.region(cx, cz, false)? {
            Some(r) => r.read(cx, cz),
            None => Ok(None),
        }
    }

    /// Store a chunk's uncompressed NBT bytes.
    pub fn write(&mut self, cx: i32, cz: i32, nbt: &[u8]) -> io::Result<()> {
        self.write_raw(cx, cz, Raw::pack(nbt)?)
    }

    /// Store a chunk that is packed already, which is best done before taking the store's lock.
    pub fn write_raw(&mut self, cx: i32, cz: i32, raw: Raw) -> io::Result<()> {
        if let Some((d, folder)) = &self.there {
            return if self.closed { Ok(()) } else { d.put_chunk(folder, cx, cz, raw, self.late) };
        }
        if let Some((t, folder)) = crate::cluster::depot::twin_of(&self.dir).filter(|_| !self.closed) {
            t.chunk(&folder, (cx, cz), &raw, self.late);
        }
        self.write_here(cx, cz, raw)
    }

    /// The same, and the machine that stands in for this one hears of it in some other way.
    pub fn write_here(&mut self, cx: i32, cz: i32, raw: Raw) -> io::Result<()> {
        if self.frozen.is_some() && !self.closed {
            self.keep(cx, cz)?;
        }
        match self.region(cx, cz, true)? {
            Some(r) => r.write(cx, cz, raw),
            None => Ok(()), // closed
        }
    }

    /// All that was written is on the disk, and the files say so. (Until then, whoever finds the
    /// files after a crash gets the chunks as they were at the last `flush`.)
    pub fn flush(&mut self) -> io::Result<()> {
        if let Some((d, _)) = &self.there {
            return d.flush();
        }
        // (One that fails is no reason to leave the others.)
        self.open.values_mut().map(|r| r.sync()).fold(Ok(()), |all, r| all.and(r))
    }

    /// Whether `flush` has anything to do.
    pub fn waits(&self) -> bool {
        self.open.values().any(|r| !r.begun.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn write_read_roundtrip() {
        let dir = std::env::temp_dir().join(format!("flint-region-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = RegionStore::new(dir.clone());
        let a: Vec<u8> = (0..100_000u32).map(|i| (i % 7) as u8).collect();
        let b: Vec<u8> = (0..3000u32).map(|i| (i * 31 % 251) as u8).collect();
        s.write(0, 0, &a).unwrap();
        s.write(-1, 5, &b).unwrap();
        s.write(0, 0, &b).unwrap(); // rewrite smaller
        drop(s);
        let mut s = RegionStore::new(dir.clone());
        assert_eq!(s.read(0, 0).unwrap().unwrap(), b);
        assert_eq!(s.read(-1, 5).unwrap().unwrap(), b);
        assert!(s.read(3, 3).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Files nobody used for a while are closed, with all that was written in them; others stay.
    #[test]
    fn idle_files_are_closed() {
        let dir = std::env::temp_dir().join(format!("flint-region-idle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = RegionStore::new(dir.clone());
        s.write(0, 0, b"one").unwrap();
        s.write(40, 0, b"two").unwrap();
        for _ in 0..=STILL {
            s.forget_idle();
            assert_eq!(s.read(40, 0).unwrap().unwrap(), b"two");
        }
        assert_eq!(s.open.keys().collect::<Vec<_>>(), [&(1, 0)]);
        // (Somebody else finds it whole, and so does this store.)
        assert_eq!(RegionStore::new(dir.clone()).read(0, 0).unwrap().unwrap(), b"one");
        s.write(0, 1, b"three").unwrap();
        assert_eq!((s.read(0, 0).unwrap().unwrap(), s.read(0, 1).unwrap().unwrap()), (b"one".to_vec(), b"three".to_vec()));
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Whenever the server is killed: the files as they are at that moment have each chunk as it
    /// was at the last `flush`, or a newer one, and whole.
    #[test]
    fn as_the_files_are_between() {
        let dir = std::env::temp_dir().join(format!("flint-region-between-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (own, found) = (dir.join("own"), dir.join("found"));
        // What a new server would find now.
        let look = || {
            let _ = std::fs::remove_dir_all(&found);
            std::fs::create_dir_all(&found).unwrap();
            for f in std::fs::read_dir(&own).unwrap().flatten() {
                std::fs::copy(f.path(), found.join(f.file_name())).unwrap();
            }
            RegionStore::new(found.clone())
        };
        let mut x = 7u32;
        let mut noise = |n: usize| (0..n).map(|_| { x = x.wrapping_mul(1_103_515_245).wrapping_add(12345); (x >> 16) as u8 }).collect::<Vec<u8>>();
        let mut s = RegionStore::new(own.clone());
        let mut saved: Vec<Vec<u8>> = (0..40).map(|i| noise(3000 + i * 700)).collect();
        saved[7] = noise(1_200_000);
        for (i, c) in saved.iter().enumerate() {
            s.write(i as i32 % 32, i as i32 / 32, c).unwrap();
        }
        s.flush().unwrap();
        assert!(!s.waits());
        for round in 0..200usize {
            let i = round * 13 % 40;
            // (Now and then one that is too large for the file, or was.)
            let new = noise(if round % 29 == 3 { 1_100_000 } else { 100 + round * 997 % 60_000 });
            s.write(i as i32 % 32, i as i32 / 32, &new).unwrap();
            assert!(s.read(i as i32 % 32, i as i32 / 32).unwrap().unwrap() == new);
            let mut f = look();
            let there = f.read(i as i32 % 32, i as i32 / 32).unwrap().unwrap();
            assert!(there == saved[i] || there == new, "chunk {i} in round {round}");
            for j in (0..40).filter(|&j| j != i) {
                assert!(f.read(j as i32 % 32, j as i32 / 32).unwrap().unwrap() == saved[j], "chunk {j} in round {round}");
            }
            if round % 3 == 0 {
                s.flush().unwrap();
            }
            if !s.waits() || there == new {
                saved[i] = new;
                s.flush().unwrap();
            } else {
                // Written again before the header knew of it.
                s.write(i as i32 % 32, i as i32 / 32, &saved[i].clone()).unwrap();
                s.flush().unwrap();
            }
        }
        // The room of what is gone is used again.
        let len = std::fs::metadata(own.join("r.0.0.mca")).unwrap().len();
        assert!(len < 40 * 64 * 1024 + 2 * 1024 * 1024, "{len} bytes");
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A frozen store tells how everything was, whatever is written meanwhile: over chunks that
    /// were there, beside them and in regions that were not.
    #[test]
    fn frozen_as_it_was() {
        let dir = std::env::temp_dir().join(format!("flint-region-frozen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let shared = RegionStore::shared(&dir);
        assert!(Arc::ptr_eq(&shared, &RegionStore::shared(&dir)));
        let mut s = shared.lock();
        // (More than a region file's 255 sectors, however well it packs: it is beside the file.)
        let mut x = 1u32;
        let mut large = || (0..1_200_000).map(|_| { x = x.wrapping_mul(1_103_515_245).wrapping_add(12345); (x >> 16) as u8 }).collect::<Vec<u8>>();
        let first = large();
        s.write(0, 0, b"one").unwrap();
        s.write(-31, 5, &first).unwrap();
        s.write(33, 0, b"other region").unwrap();
        let before = s.frozen_table((0, 0)).unwrap().unwrap();
        s.freeze();
        s.write(0, 0, b"two").unwrap();
        s.write(0, 0, b"three").unwrap();
        s.write(1, 0, b"new").unwrap();
        s.write(-31, 5, &large()).unwrap();
        s.write(100, 100, b"new region").unwrap();
        let read = |s: &mut RegionStore, region, of: &[u16]| {
            let mut got = Vec::new();
            s.frozen_chunks(region, of, &mut |i, raw| { got.push((i, raw.unwrap().map(|r| r.unpack().unwrap()))); true }).unwrap();
            got
        };
        let t = s.frozen_table((0, 0)).unwrap().unwrap();
        assert_eq!((t.print, t.written.iter().flatten().count()), (before.print, 1));
        assert_eq!(read(&mut s, (0, 0), &[0]), [(0, Some(b"one".to_vec()))]);
        assert_eq!(read(&mut s, (0, 0), &[0]), [(0, Some(b"one".to_vec()))], "as often as one likes");
        assert_eq!(read(&mut s, (-1, 0), &[5 * 32 + 1]), [(161, Some(first))]);
        assert_eq!(read(&mut s, (1, 0), &[1]), [(1, Some(b"other region".to_vec()))]);
        assert!(s.frozen_table((3, 3)).unwrap().is_none(), "there was no such file");
        s.frozen_done((0, 0));
        s.write(0, 0, b"four").unwrap();
        assert!(s.frozen.as_ref().unwrap().was.keys().all(|r| *r != (0, 0)));
        s.thaw();
        // Written twice in a second, and the table is another one each time.
        let a = s.frozen_table((0, 0)).unwrap().unwrap();
        s.write(0, 0, b"four").unwrap();
        let b = s.frozen_table((0, 0)).unwrap().unwrap();
        assert!(a.print != b.print && a.written[0] < b.written[0] && before.print != a.print);
        // A file made anew has the times it is given.
        let made = RegionFile::make(&dir.join("r.9.9.mca"), [(288, 289, 77, Raw::pack(b"x").unwrap())].into_iter().map(Ok)).unwrap();
        let t = s.frozen_table((9, 9)).unwrap().unwrap();
        assert_eq!((t.print, t.written[32]), (made.print, Some(77)));
        assert_eq!(s.read(288, 289).unwrap().unwrap(), b"x");
        s.close();
        drop(s);
        assert!(!Arc::ptr_eq(&shared, &RegionStore::shared(&dir)), "a closed one is not given to anybody else");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// XXH32's published values, and lz4-java's block stream both ways: several blocks, a
    /// block that doesn't shrink (kept raw), the empty end block.
    #[test]
    fn lz4_block_stream_like_lz4_java() {
        assert_eq!(xxh32(b"", 0), 0x02CC_5D05);
        assert_eq!(xxh32(b"abc", 0), 0x32D1_53FF);
        assert_eq!(xxh32(b"Nobody inspects the spammish repetition", 0), 0xE229_3B2F);
        let mut data: Vec<u8> = (0..200_000u32).map(|i| (i % 13) as u8).collect();
        let mut x = 1u32;
        data.extend((0..70_000).map(|_| {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (x >> 16) as u8
        }));
        let packed = lz4_stream(&data);
        assert_eq!(&packed[..8], b"LZ4Block");
        assert_eq!(packed[8], 0x26, "first block compressed at level 6");
        assert_eq!(&packed[packed.len() - 21..packed.len() - 13], b"LZ4Block");
        assert_eq!(packed[packed.len() - 13], 0x16, "ends with an empty raw block");
        assert_eq!(lz4_unstream(&packed).unwrap(), data);
        let mut broken = packed.clone();
        broken[30] ^= 1;
        assert!(lz4_unstream(&broken).is_err(), "the checksum catches a changed byte");
    }
}
