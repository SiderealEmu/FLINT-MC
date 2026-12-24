//! Anvil region files (`r.X.Z.mca`): 32x32 chunks, 4 KiB sectors, compressed NBT.
//!
//! Compatible with vanilla: reads gzip (1), zlib (2), uncompressed (3) and LZ4 (4, the
//! block stream of lz4-java that vanilla uses); external `.mcc` files for oversized chunks
//! are supported. Writes zlib like vanilla's default, or what `configure` picked (vanilla
//! region-file-compression and sync-chunk-writes).

use flate2::read::GzDecoder;
use crate::net::deflate::with_deflater;
use flate2::{Decompress, FlushDecompress, Status};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const SECTOR: u64 = 4096;
const EXTERNAL: u8 = 0x80;

/// How new chunk data is compressed (`RegionFileVersion.getSelected`): 2 deflate, 3 none,
/// 4 LZ4. Set once at startup by `configure`.
static WRITE_KIND: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);
/// Each chunk write goes through to the disk before returning (vanilla opens region files
/// with DSYNC when sync-chunk-writes is on).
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
            if off >= 2 && cnt > 0 && (off as usize + cnt as usize) <= used.len() {
                locations[i] = (off, cnt);
                for s in off as usize..off as usize + cnt as usize {
                    used[s] = true;
                }
            }
        }
        Ok(Self { path: path.to_path_buf(), file, locations, timestamps, used })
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

    /// Store a chunk (`Raw::pack`).
    pub fn write(&mut self, x: i32, z: i32, raw: Raw) -> io::Result<()> {
        use std::sync::atomic::Ordering;
        let Raw { kind, data, .. } = raw;
        let idx = Self::index(x, z);
        let (old_off, old_cnt) = self.locations[idx];
        for s in old_off as usize..old_off as usize + old_cnt as usize {
            if s >= 2 && s < self.used.len() {
                self.used[s] = false;
            }
        }
        let needed = (data.len() + 5).div_ceil(SECTOR as usize);
        let (payload, kind) = if needed > 255 {
            std::fs::write(self.external_path(x, z), &data)?;
            if SYNC_WRITES.load(Ordering::Relaxed) {
                File::open(self.external_path(x, z))?.sync_data()?;
            }
            (Vec::new(), kind | EXTERNAL)
        } else {
            let _ = std::fs::remove_file(self.external_path(x, z));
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
        for s in start..start + count {
            self.used[s] = true;
        }
        let mut sector = Vec::with_capacity(count * SECTOR as usize);
        sector.extend_from_slice(&((payload.len() + 1) as u32).to_be_bytes());
        sector.push(kind);
        sector.extend_from_slice(&payload);
        sector.resize(count * SECTOR as usize, 0);
        self.file.seek(SeekFrom::Start(start as u64 * SECTOR))?;
        self.file.write_all(&sector)?;
        self.locations[idx] = (start as u32, count as u8);
        self.timestamps[idx] = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(0);
        let loc = ((start as u32) << 8) | count as u32;
        self.file.seek(SeekFrom::Start(idx as u64 * 4))?;
        self.file.write_all(&loc.to_be_bytes())?;
        self.file.seek(SeekFrom::Start(4096 + idx as u64 * 4))?;
        self.file.write_all(&self.timestamps[idx].to_be_bytes())?;
        if SYNC_WRITES.load(Ordering::Relaxed) {
            self.file.sync_data()?;
        }
        Ok(())
    }

    pub fn sync(&mut self) -> io::Result<()> {
        self.file.sync_data()
    }
}

/// A chunk as a region file has it.
pub struct Raw {
    kind: u8,
    data: Vec<u8>,
    /// Where in `data` it starts.
    from: usize,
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

    /// How many bytes it takes.
    #[cfg(test)]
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

/// A whole zlib stream, unpacked in one go with what the thread keeps for it.
fn inflate(data: &[u8]) -> io::Result<Vec<u8>> {
    thread_local!(static INFLATE: std::cell::RefCell<Decompress> = std::cell::RefCell::new(Decompress::new(true)));
    INFLATE.with_borrow_mut(|z| {
        z.reset(true);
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
    open: HashMap<(i32, i32), RegionFile>,
    /// The dimension is gone: nothing is read or written any more.
    closed: bool,
}

impl RegionStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, open: HashMap::new(), closed: false }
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
            if self.open.len() >= 256 {
                self.open.clear(); // keep the fd count bounded
            }
            self.open.insert(key, RegionFile::open(&path, create)?);
        }
        Ok(self.open.get_mut(&key))
    }

    /// Copy a region's file into another folder. (Nobody writes in it meanwhile: that would
    /// take this store.)
    pub fn copy(&self, (rx, rz): (i32, i32), to: &Path) -> io::Result<()> {
        let name = format!("r.{rx}.{rz}.mca");
        std::fs::create_dir_all(to)?;
        std::fs::copy(self.dir.join(&name), to.join(&name)).map(drop)
    }

    /// The regions with a file here, sorted.
    pub fn regions(&self) -> Vec<(i32, i32)> {
        let name = |n: &str| {
            let mut it = n.strip_prefix("r.")?.strip_suffix(".mca")?.split('.');
            let at = (it.next()?.parse().ok()?, it.next()?.parse().ok()?);
            it.next().is_none().then_some(at)
        };
        let mut v: Vec<(i32, i32)> =
            std::fs::read_dir(&self.dir).into_iter().flatten().filter_map(|e| name(&e.ok()?.file_name().to_string_lossy())).collect();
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
        matches!(self.region(cx, cz, false), Ok(Some(r)) if r.locations[RegionFile::index(cx, cz)].0 != 0)
    }

    /// Uncompressed NBT bytes of a chunk, if present.
    pub fn read(&mut self, cx: i32, cz: i32) -> io::Result<Option<Vec<u8>>> {
        self.read_raw(cx, cz)?.map(Raw::unpack).transpose()
    }

    /// A chunk as the file has it, if present: whoever holds the store's lock can let go of it
    /// before unpacking, which takes far longer than the reading.
    pub fn read_raw(&mut self, cx: i32, cz: i32) -> io::Result<Option<Raw>> {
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
        match self.region(cx, cz, true)? {
            Some(r) => r.write(cx, cz, raw),
            None => Ok(()), // closed
        }
    }

    pub fn flush(&mut self) -> io::Result<()> {
        for r in self.open.values_mut() {
            r.sync()?;
        }
        Ok(())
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
