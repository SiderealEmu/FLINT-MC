//! LevelDB as Bedrock's worlds use it: read whole and never changed, or written anew. (Mojang's own
//! differs from Google's in one thing: its blocks are packed with zlib.)
//!
//! A world is only looked at here, never opened the way the game does it: that would move what is in
//! its logs and tidy up. Should its list of files be broken, all tables and logs that are there are
//! read, and what was written last counts.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MAGIC: u64 = 0xdb47_7524_8b80_fb57;
const FOOTER: usize = 48;
/// The kind of block and its checksum.
const TRAILER: usize = 5;
/// A log is written in pieces of this size.
const PIECE: usize = 32 << 10;
/// No block of a table is as long as this unpacked.
const LONGEST: u64 = 512 << 20;
/// Tables are written this long, and their blocks.
const TABLE: u64 = 32 << 20;
const BLOCK: usize = 64 << 10;

fn broken(what: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.into())
}

// ---------------------------------------------------------------- bytes

fn varint(b: &mut &[u8]) -> io::Result<u64> {
    let mut v = 0;
    for shift in (0..64).step_by(7) {
        let (&n, rest) = b.split_first().ok_or_else(|| broken("a number is cut off"))?;
        *b = rest;
        v |= ((n & 127) as u64) << shift;
        if n < 128 {
            return Ok(v);
        }
    }
    Err(broken("a number is too long"))
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 128 {
        out.push(v as u8 | 128);
        v >>= 7;
    }
    out.push(v as u8);
}

fn take<'a>(b: &mut &'a [u8], n: usize) -> io::Result<&'a [u8]> {
    let (a, rest) = b.split_at_checked(n).ok_or_else(|| broken("a record is cut off"))?;
    *b = rest;
    Ok(a)
}

fn text<'a>(b: &mut &'a [u8]) -> io::Result<&'a [u8]> {
    let n = varint(b)?;
    take(b, n as usize)
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// CRC-32C, masked as LevelDB stores it.
fn checksum(parts: [&[u8]; 2]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut t = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let (mut c, mut k) = (i as u32, 0);
            while k < 8 {
                c = if c & 1 != 0 { c >> 1 ^ 0x82f6_3b78 } else { c >> 1 };
                k += 1;
            }
            t[i] = c;
            i += 1;
        }
        t
    };
    let c = parts.iter().flat_map(|p| p.iter()).fold(!0u32, |c, &b| TABLE[((c ^ b as u32) & 255) as usize] ^ c >> 8);
    (!c).rotate_right(15).wrapping_add(0xa282_ead8)
}

// ---------------------------------------------------------------- logs

/// The records of a log. One that was cut off at the end, as when the power went, ends there.
fn records(log: &[u8]) -> Vec<Vec<u8>> {
    let (mut out, mut open) = (Vec::new(), None::<Vec<u8>>);
    for piece in log.chunks(PIECE) {
        let mut at = 0;
        while at + 7 <= piece.len() {
            let (n, kind) = (u16::from_le_bytes([piece[at + 4], piece[at + 5]]) as usize, piece[at + 6]);
            let Some(data) = piece.get(at + 7..at + 7 + n) else { break };
            if kind == 0 && n == 0 {
                break; // (Room that was set aside.)
            }
            if checksum([&piece[at + 6..at + 7], data]) != u32_at(piece, at) {
                open = None;
                break;
            }
            at += 7 + n;
            match kind {
                1 => out.push(data.to_vec()),
                2 => open = Some(data.to_vec()),
                _ => {
                    let Some(o) = &mut open else { continue };
                    o.extend_from_slice(data);
                    if kind == 4 {
                        out.extend(open.take());
                    }
                }
            }
        }
    }
    out
}

fn write_log(path: &Path, records: &[Vec<u8>]) -> io::Result<()> {
    let mut out: Vec<u8> = Vec::new();
    for r in records {
        let (mut rest, mut first) = (&r[..], true);
        loop {
            let left = PIECE - out.len() % PIECE;
            if left < 7 {
                out.resize(out.len() + left, 0);
                continue;
            }
            let (now, later) = rest.split_at(rest.len().min(left - 7));
            let kind = [match (first, later.is_empty()) {
                (true, true) => 1,
                (true, false) => 2,
                (false, false) => 3,
                (false, true) => 4,
            }];
            out.extend_from_slice(&checksum([&kind, now]).to_le_bytes());
            out.extend_from_slice(&(now.len() as u16).to_le_bytes());
            out.push(kind[0]);
            out.extend_from_slice(now);
            (rest, first) = (later, false);
            if rest.is_empty() {
                break;
            }
        }
    }
    let mut f = File::create(path)?;
    f.write_all(&out)?;
    f.sync_all()
}

// ---------------------------------------------------------------- tables

/// Where a block is in its file, and how long.
#[derive(Clone, Copy, Debug)]
struct Spot {
    at: u64,
    len: u64,
}

fn spot(b: &mut &[u8]) -> io::Result<Spot> {
    Ok(Spot { at: varint(b)?, len: varint(b)? })
}

/// The entries of a block, in order. The key's last 8 bytes are when it was written, and whether it was
/// taken out.
fn entries(block: &[u8], mut f: impl FnMut(&[u8], &[u8]) -> io::Result<bool>) -> io::Result<()> {
    let n = block.len().checked_sub(4).map(|at| u32_at(block, at) as usize).ok_or_else(|| broken("a block is empty"))?;
    let end = n.checked_mul(4).and_then(|n| (block.len() - 4).checked_sub(n)).ok_or_else(|| broken("a block has no end"))?;
    let mut b = &block[..end];
    let mut key: Vec<u8> = Vec::new();
    while !b.is_empty() {
        let (same, new, len) = (varint(&mut b)? as usize, varint(&mut b)? as usize, varint(&mut b)? as usize);
        if same > key.len() {
            return Err(broken("a key goes on from nothing"));
        }
        key.truncate(same);
        key.extend_from_slice(take(&mut b, new)?);
        if !f(&key, take(&mut b, len)?)? {
            break;
        }
    }
    Ok(())
}

/// A key as it was given, the number of its writing, and whether there is a value.
fn parts(key: &[u8]) -> io::Result<(&[u8], u64, bool)> {
    let (k, n) = key.split_last_chunk::<8>().ok_or_else(|| broken("a key is too short"))?;
    let n = u64::from_le_bytes(*n);
    Ok((k, n >> 8, n & 255 == 1))
}

struct Table {
    path: PathBuf,
    file: File,
    /// The last key of each block, and where it is.
    index: Vec<(Vec<u8>, Spot)>,
}

fn read_block(path: &Path, f: &File, s: Spot) -> io::Result<Vec<u8>> {
    let told = |e: io::Error| io::Error::new(e.kind(), format!("{}: {e}", path.display()));
    let read = || {
        let size = f.metadata()?.len();
        if s.at.checked_add(s.len).and_then(|e| e.checked_add(TRAILER as u64)).is_none_or(|e| e > size) {
            return Err(broken("a block is past the end of the file"));
        }
        let mut raw = vec![0; s.len as usize + TRAILER];
        read_at(f, &mut raw, s.at)?;
        let (data, trailer) = raw.split_at(s.len as usize);
        if checksum([data, &trailer[..1]]) != u32_at(trailer, 1) {
            return Err(broken("a block is damaged"));
        }
        let mut out = Vec::new();
        match trailer[0] {
            0 => {
                raw.truncate(s.len as usize);
                return Ok(raw);
            }
            2 => flate2::read::ZlibDecoder::new(data).take(LONGEST).read_to_end(&mut out)?,
            4 => flate2::read::DeflateDecoder::new(data).take(LONGEST).read_to_end(&mut out)?,
            n => return Err(broken(format!("a block is packed in a way that is not known here ({n})"))),
        };
        Ok(out)
    };
    read().map_err(told)
}

#[cfg(unix)]
fn read_at(f: &File, to: &mut [u8], at: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(f, to, at)
}

#[cfg(windows)]
fn read_at(f: &File, mut to: &mut [u8], mut at: u64) -> io::Result<()> {
    while !to.is_empty() {
        let n = std::os::windows::fs::FileExt::seek_read(f, to, at)?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        to = &mut to[n..];
        at += n as u64;
    }
    Ok(())
}

impl Table {
    fn open(path: PathBuf) -> io::Result<Table> {
        let mut file = File::open(&path)?;
        let named = |e: io::Error| io::Error::new(e.kind(), format!("{}: {e}", path.display()));
        let size = file.metadata()?.len();
        if size < FOOTER as u64 {
            return Err(named(broken("it is too short")));
        }
        let mut footer = [0; FOOTER];
        file.seek(SeekFrom::Start(size - FOOTER as u64))?;
        file.read_exact(&mut footer)?;
        if footer[40..] != MAGIC.to_le_bytes() {
            return Err(named(broken("it is no table of LevelDB")));
        }
        let mut b = &footer[..40];
        let index_at = spot(&mut b).and_then(|_| spot(&mut b)).map_err(named)?;
        let mut index = Vec::new();
        entries(&read_block(&path, &file, index_at)?, |k, mut v| {
            index.push((parts(k)?.0.to_vec(), spot(&mut v)?));
            Ok(true)
        })
        .map_err(named)?;
        Ok(Table { path, file, index })
    }

    fn block(&self, i: usize) -> io::Result<Vec<u8>> {
        read_block(&self.path, &self.file, self.index[i].1)
    }
}

// ---------------------------------------------------------------- reading

/// What was written of a key last: its number, and the value unless it was taken out.
type Last = (u64, Option<Vec<u8>>);

/// The database of a world.
pub struct Db {
    tables: Vec<Table>,
    /// What stands in the logs alone.
    recent: BTreeMap<Vec<u8>, Last>,
}

/// Blocks that were unpacked just now, by table and number.
#[derive(Default)]
pub struct Cache {
    blocks: HashMap<(usize, usize), (u64, Arc<Vec<u8>>)>,
    time: u64,
}

/// Blocks one [`Cache`] keeps (of up to 160 KB, a few chunks each).
const KEPT: usize = 48;

impl Cache {
    fn block(&mut self, db: &Db, table: usize, i: usize) -> io::Result<Arc<Vec<u8>>> {
        self.time += 1;
        if let Some((used, b)) = self.blocks.get_mut(&(table, i)) {
            *used = self.time;
            return Ok(b.clone());
        }
        let b = Arc::new(db.tables[table].block(i)?);
        if self.blocks.len() >= KEPT {
            let oldest = self.blocks.iter().min_by_key(|(_, b)| b.0).map(|(k, _)| *k);
            oldest.map(|k| self.blocks.remove(&k));
        }
        self.blocks.insert((table, i), (self.time, b.clone()));
        Ok(b)
    }
}

/// The files that count: the numbers of the tables, and the first log that is not in them yet.
fn listed(dir: &Path) -> io::Result<(Vec<u64>, u64, u64)> {
    let current = std::fs::read_to_string(dir.join("CURRENT"))?;
    // (It names a file beside it, and no other place.)
    let list = current.trim();
    if !list.strip_prefix("MANIFEST-").is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit())) {
        return Err(broken("CURRENT names no list of files"));
    }
    let manifest = std::fs::read(dir.join(list))?;
    let (mut live, mut log, mut before) = (std::collections::BTreeSet::new(), 0, 0);
    let all = records(&manifest);
    if all.is_empty() {
        return Err(broken("its list of files is empty"));
    }
    for r in &all {
        let mut b = &r[..];
        while !b.is_empty() {
            match varint(&mut b)? {
                1 => drop(text(&mut b)?),
                2 => log = varint(&mut b)?,
                3 | 4 => drop(varint(&mut b)?),
                5 => {
                    varint(&mut b)?;
                    text(&mut b)?;
                }
                6 => {
                    varint(&mut b)?;
                    live.remove(&varint(&mut b)?);
                }
                7 => {
                    varint(&mut b)?;
                    live.insert(varint(&mut b)?);
                    varint(&mut b)?;
                    text(&mut b)?;
                    text(&mut b)?;
                }
                9 => before = varint(&mut b)?,
                n => return Err(broken(format!("its list of files says something that is not known here ({n})"))),
            }
        }
    }
    Ok((live.into_iter().collect(), log, before))
}

impl Db {
    /// The database in this folder, as it is. `news` is told of what is damaged.
    pub fn read(dir: &Path, news: &mut dyn FnMut(String)) -> io::Result<Db> {
        let (mut tables, mut logs) = (BTreeMap::new(), BTreeMap::new());
        for f in std::fs::read_dir(dir)? {
            let path = f?.path();
            let (Some(n), Some(kind)) = (path.file_stem().and_then(|s| s.to_str()?.parse::<u64>().ok()), path.extension().and_then(|e| e.to_str())) else { continue };
            match kind {
                "ldb" | "sst" => drop(tables.insert(n, path)),
                "log" => drop(logs.insert(n, path)),
                _ => {}
            }
        }
        match listed(dir) {
            Ok((live, log, before)) if live.iter().all(|n| tables.contains_key(n)) => {
                tables.retain(|n, _| live.binary_search(n).is_ok());
                logs.retain(|n, _| *n >= log || *n == before);
            }
            Ok((live, ..)) => {
                let gone = live.iter().filter(|n| !tables.contains_key(n)).count();
                news(format!("{gone} file(s) of the world are missing from {}: what was in them is lost", dir.display()));
            }
            Err(e) => news(format!("The world's list of files cannot be read ({e}): all files that are there are taken")),
        }
        let mut db = Db { tables: Vec::new(), recent: BTreeMap::new() };
        for path in tables.into_values() {
            match Table::open(path) {
                Ok(t) => db.tables.push(t),
                Err(e) => news(format!("A file of the world cannot be read, and what is in it is lost: {e}")),
            }
        }
        for path in logs.into_values() {
            for r in records(&std::fs::read(&path)?) {
                if let Err(e) = db.replay(&r) {
                    news(format!("{}: {e}", path.display()));
                }
            }
        }
        if db.tables.is_empty() && db.recent.is_empty() {
            return Err(broken(format!("there is nothing in {}", dir.display())));
        }
        Ok(db)
    }

    /// Takes in what one record of a log says.
    fn replay(&mut self, r: &[u8]) -> io::Result<()> {
        let mut b = r;
        let mut n = u64::from_le_bytes(take(&mut b, 8)?.try_into().unwrap());
        take(&mut b, 4)?;
        while let Some((&kind, rest)) = b.split_first() {
            b = rest;
            let key = text(&mut b)?.to_vec();
            let value = if kind == 1 { Some(text(&mut b)?.to_vec()) } else { None };
            let new = self.recent.get(&key).is_none_or(|was| was.0 <= n);
            if new {
                self.recent.insert(key, (n, value));
            }
            n += 1;
        }
        Ok(())
    }

    pub fn get(&self, key: &[u8], cache: &mut Cache) -> io::Result<Option<Vec<u8>>> {
        if let Some((_, v)) = self.recent.get(key) {
            // (Nothing in a table is newer than the logs.)
            return Ok(v.clone());
        }
        let mut last: Option<Last> = None;
        for (t, table) in self.tables.iter().enumerate() {
            // (A key may be in two blocks, once as it was before: the first has the newest.)
            let i = table.index.partition_point(|(k, _)| k.as_slice() < key);
            if i == table.index.len() {
                continue;
            }
            entries(&cache.block(self, t, i)?, |k, v| {
                let (k, n, there) = parts(k)?;
                if k == key && last.as_ref().is_none_or(|l| l.0 < n) {
                    last = Some((n, there.then(|| v.to_vec())));
                }
                Ok(k < key)
            })?;
        }
        Ok(last.and_then(|l| l.1))
    }

    /// Calls `f` with every key that was ever written and not tidied up since, in no order and maybe
    /// more than once. Blocks that cannot be read are told of and left out.
    pub fn each_key(&self, f: &(dyn Fn(&[u8]) + Sync), news: &(dyn Fn(String) + Sync)) {
        use rayon::prelude::*;
        self.recent.iter().filter(|(_, v)| v.1.is_some()).for_each(|(k, _)| f(k));
        self.tables.par_iter().for_each(|t| {
            for i in 0..t.index.len() {
                let read = t.block(i).and_then(|b| {
                    entries(&b, |k, _| {
                        let (k, _, there) = parts(k)?;
                        if there {
                            f(k);
                        }
                        Ok(true)
                    })
                });
                if let Err(e) = read {
                    news(format!("Some of the world is lost: {e}"));
                }
            }
        });
    }
}

// ---------------------------------------------------------------- writing

struct BlockOut {
    data: Vec<u8>,
    restarts: Vec<u32>,
    /// Entries since the last whole key.
    since: usize,
    last: Vec<u8>,
}

impl BlockOut {
    fn new() -> Self {
        BlockOut { data: Vec::new(), restarts: vec![0], since: 0, last: Vec::new() }
    }

    fn put(&mut self, key: &[u8], value: &[u8], every: usize) {
        let mut same = 0;
        if self.since < every {
            same = self.last.iter().zip(key).take_while(|(a, b)| a == b).count();
        } else {
            self.restarts.push(self.data.len() as u32);
            self.since = 0;
        }
        for n in [same, key.len() - same, value.len()] {
            put_varint(&mut self.data, n as u64);
        }
        self.data.extend_from_slice(&key[same..]);
        self.data.extend_from_slice(value);
        self.last.clear();
        self.last.extend_from_slice(key);
        self.since += 1;
    }

    fn finish(mut self) -> Vec<u8> {
        for r in &self.restarts {
            self.data.extend_from_slice(&r.to_le_bytes());
        }
        self.data.extend_from_slice(&(self.restarts.len() as u32).to_le_bytes());
        self.data
    }
}

/// A table on its way to the disk. Its keys come in order.
struct TableOut {
    out: BufWriter<File>,
    at: u64,
    block: BlockOut,
    index: BlockOut,
    first: Vec<u8>,
    last: Vec<u8>,
}

impl TableOut {
    fn new(path: &Path) -> io::Result<Self> {
        Ok(TableOut { out: BufWriter::new(File::create(path)?), at: 0, block: BlockOut::new(), index: BlockOut::new(), first: Vec::new(), last: Vec::new() })
    }

    fn write_block(&mut self, data: Vec<u8>) -> io::Result<Vec<u8>> {
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(&data)?;
        let packed = z.finish()?;
        let (kind, data) = if packed.len() < data.len() { (4u8, packed) } else { (0, data) };
        let mut handle = Vec::new();
        put_varint(&mut handle, self.at);
        put_varint(&mut handle, data.len() as u64);
        self.out.write_all(&data)?;
        self.out.write_all(&[kind])?;
        self.out.write_all(&checksum([&data, &[kind]]).to_le_bytes())?;
        self.at += (data.len() + TRAILER) as u64;
        Ok(handle)
    }

    fn end_block(&mut self) -> io::Result<()> {
        let block = std::mem::replace(&mut self.block, BlockOut::new());
        let handle = self.write_block(block.finish())?;
        let last = std::mem::take(&mut self.last);
        self.index.put(&last, &handle, 1);
        self.last = last;
        Ok(())
    }

    /// `key` with its number behind it.
    fn put(&mut self, key: &[u8], value: &[u8]) -> io::Result<()> {
        if self.first.is_empty() {
            self.first = key.to_vec();
        }
        self.block.put(key, value, 16);
        self.last.clear();
        self.last.extend_from_slice(key);
        if self.block.data.len() >= BLOCK {
            self.end_block()?;
        }
        Ok(())
    }

    /// Its length, its first key and its last.
    fn finish(mut self) -> io::Result<(u64, Vec<u8>, Vec<u8>)> {
        if !self.block.data.is_empty() {
            self.end_block()?;
        }
        let mut footer = self.write_block(BlockOut::new().finish())?;
        let index = std::mem::replace(&mut self.index, BlockOut::new());
        footer.extend(self.write_block(index.finish())?);
        footer.resize(40, 0);
        footer.extend_from_slice(&MAGIC.to_le_bytes());
        self.out.write_all(&footer)?;
        let f = self.out.into_inner().map_err(|e| e.into_error())?;
        f.sync_all()?;
        Ok((self.at + FOOTER as u64, self.first, self.last))
    }
}

/// Everything is given one and the same number: no key is written twice.
fn numbered(key: &[u8]) -> Vec<u8> {
    let mut k = Vec::with_capacity(key.len() + 8);
    k.extend_from_slice(key);
    k.extend_from_slice(&(1u64 << 8 | 1).to_le_bytes());
    k
}

/// A database that is made: keys come in any order, from any thread, and each only once.
pub struct Maker {
    dir: PathBuf,
    waiting: parking_lot::Mutex<(Vec<(Vec<u8>, Vec<u8>)>, usize)>,
    /// Sorted parts that are on the disk already.
    runs: parking_lot::Mutex<Vec<PathBuf>>,
    most: usize,
}

impl Maker {
    pub fn new(dir: &Path) -> io::Result<Maker> {
        std::fs::create_dir_all(dir)?;
        Ok(Maker { dir: dir.into(), waiting: Default::default(), runs: Default::default(), most: 64 << 20 })
    }

    pub fn put(&self, key: Vec<u8>, value: Vec<u8>) -> io::Result<()> {
        self.put_all(vec![(key, value)])
    }

    pub fn put_all(&self, all: Vec<(Vec<u8>, Vec<u8>)>) -> io::Result<()> {
        let full = {
            let mut w = self.waiting.lock();
            w.1 += all.iter().map(|(k, v)| k.len() + v.len() + 64).sum::<usize>();
            w.0.extend(all);
            if w.1 < self.most {
                return Ok(());
            }
            w.1 = 0;
            std::mem::take(&mut w.0)
        };
        self.write_run(full)
    }

    fn write_run(&self, mut all: Vec<(Vec<u8>, Vec<u8>)>) -> io::Result<()> {
        all.sort_unstable();
        let path = {
            let mut runs = self.runs.lock();
            let path = self.dir.join(format!("part_{}.tmp", runs.len()));
            runs.push(path.clone());
            path
        };
        let mut out = TableOut::new(&path)?;
        for (k, v) in &all {
            out.put(&numbered(k), v)?;
        }
        out.finish().map(drop)
    }

    /// Writes the tables, and last the files that say what there is.
    pub fn finish(self) -> io::Result<()> {
        let rest = std::mem::take(&mut self.waiting.lock().0);
        if !rest.is_empty() {
            self.write_run(rest)?;
        }
        let runs = std::mem::take(&mut *self.runs.lock());
        let mut readers = runs.iter().map(|p| Run::open(p.clone())).collect::<io::Result<Vec<_>>>()?;
        let mut heap: std::collections::BinaryHeap<_> = readers.iter().enumerate().filter_map(|(i, r)| Some(std::cmp::Reverse((r.now.as_ref()?.0.clone(), i)))).collect();
        let (mut made, mut table, mut number) = (Vec::new(), None::<TableOut>, 5u64);
        let name = |n: u64| self.dir.join(format!("{n:06}.ldb"));
        let mut before = Vec::new();
        while let Some(std::cmp::Reverse((key, i))) = heap.pop() {
            let (_, value) = readers[i].now.take().expect("it was looked at");
            readers[i].step()?;
            if let Some((k, _)) = &readers[i].now {
                heap.push(std::cmp::Reverse((k.clone(), i)));
            }
            debug_assert!(key > before, "a key came twice: {key:02x?}");
            if key == before {
                continue;
            }
            let t = match &mut table {
                Some(t) => t,
                none => none.insert(TableOut::new(&name(number))?),
            };
            t.put(&key, &value)?;
            before = key;
            if t.at >= TABLE {
                made.push((number, table.take().expect("it is there").finish()?));
                number += 1;
            }
        }
        if let Some(t) = table {
            made.push((number, t.finish()?));
            number += 1;
        }
        drop(readers);
        for r in runs {
            std::fs::remove_file(r)?;
        }
        // One record that says it all: the tables on the last level, where nothing is tidied up.
        let mut edit = vec![1];
        put_varint(&mut edit, 26);
        edit.extend_from_slice(b"leveldb.BytewiseComparator");
        for (what, n) in [(2, number), (9, 0), (3, number + 1), (4, 1)] {
            edit.push(what);
            put_varint(&mut edit, n);
        }
        for (n, (len, first, last)) in &made {
            edit.extend_from_slice(&[7, 6]);
            put_varint(&mut edit, *n);
            put_varint(&mut edit, *len);
            for k in [first, last] {
                put_varint(&mut edit, k.len() as u64);
                edit.extend_from_slice(k);
            }
        }
        write_log(&self.dir.join("MANIFEST-000004"), &[edit])?;
        write_log(&self.dir.join(format!("{number:06}.log")), &[])?;
        std::fs::write(self.dir.join("CURRENT"), "MANIFEST-000004\n")
    }
}

/// A sorted part, read from its beginning to its end.
struct Run {
    table: Table,
    block: usize,
    /// The block's entries, the next one last.
    read: Vec<(Vec<u8>, Vec<u8>)>,
    now: Option<(Vec<u8>, Vec<u8>)>,
}

impl Run {
    fn open(path: PathBuf) -> io::Result<Run> {
        let mut r = Run { table: Table::open(path)?, block: 0, read: Vec::new(), now: None };
        r.step()?;
        Ok(r)
    }

    fn step(&mut self) -> io::Result<()> {
        if self.read.is_empty() && self.block < self.table.index.len() {
            let read = &mut self.read;
            entries(&self.table.block(self.block)?, |k, v| {
                read.push((k.to_vec(), v.to_vec()));
                Ok(true)
            })?;
            read.reverse();
            self.block += 1;
        }
        self.now = self.read.pop();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flint-leveldb-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn quiet() -> impl FnMut(String) {
        |s| panic!("{s}")
    }

    #[test]
    fn checksums_are_leveldbs() {
        // (RFC 3720: 32 bytes of zeros.)
        let unmasked = checksum([&[0; 32], &[]]).wrapping_sub(0xa282_ead8).rotate_left(15);
        assert_eq!(unmasked, 0x8a91_36aa);
    }

    #[test]
    fn what_is_written_is_read() {
        let dir = folder("made");
        let mut m = Maker::new(&dir).unwrap();
        m.most = 300_000;
        let mut rng = fastrand::Rng::with_seed(4);
        let mut all = BTreeMap::new();
        for i in 0..5000u32 {
            let key: Vec<u8> = [&rng.u32(..).to_le_bytes()[..], &i.to_le_bytes()].concat();
            let value: Vec<u8> = (0..rng.usize(..800)).map(|_| rng.u8(..20)).collect();
            m.put(key.clone(), value.clone()).unwrap();
            all.insert(key, value);
        }
        m.put(b"long".to_vec(), vec![7; 3 << 20]).unwrap();
        all.insert(b"long".to_vec(), vec![7; 3 << 20]);
        assert!(m.runs.lock().len() > 3);
        m.finish().unwrap();
        let db = Db::read(&dir, &mut quiet()).unwrap();
        let mut cache = Cache::default();
        assert!(all.iter().all(|(k, v)| db.get(k, &mut cache).unwrap().as_ref() == Some(v)));
        assert_eq!((db.get(b"lone", &mut cache).unwrap(), db.get(b"\xff\xff\xff\xff\xff", &mut cache).unwrap()), (None, None));
        let found = Mutex::new(Vec::new());
        db.each_key(&|k| found.lock().unwrap().push(k.to_vec()), &|e| panic!("{e}"));
        let mut found = found.into_inner().unwrap();
        found.sort();
        assert!(found.iter().eq(all.keys()));
        // Without the list of files it is all there still.
        std::fs::remove_file(dir.join("CURRENT")).unwrap();
        let mut said = 0;
        let db = Db::read(&dir, &mut |_| said += 1).unwrap();
        assert_eq!((said, db.get(b"long", &mut cache).unwrap().map(|v| v.len())), (1, Some(3 << 20)));
        // A damaged block is an error, no panic.
        let table = std::fs::read_dir(&dir).unwrap().flatten().map(|f| f.path()).find(|p| p.extension().is_some_and(|e| e == "ldb")).unwrap();
        let mut bytes = std::fs::read(&table).unwrap();
        bytes[100] ^= 1;
        std::fs::write(&table, bytes).unwrap();
        let db = Db::read(&dir, &mut |_| {}).unwrap();
        let lost = Mutex::new(0);
        db.each_key(&|_| {}, &|_| *lost.lock().unwrap() += 1);
        assert_eq!(lost.into_inner().unwrap(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The log has what was written last, also what was taken out, and may be cut off.
    #[test]
    fn logs_count_more_than_tables() {
        let dir = folder("log");
        let m = Maker::new(&dir).unwrap();
        for k in ["a", "b", "c"] {
            m.put(k.into(), b"old".to_vec()).unwrap();
        }
        m.finish().unwrap();
        let batch = |n: u64, puts: &[(&str, Option<&[u8]>)]| {
            let mut r = n.to_le_bytes().to_vec();
            r.extend_from_slice(&(puts.len() as u32).to_le_bytes());
            for (k, v) in puts {
                r.push(v.is_some() as u8);
                for t in std::iter::once(k.as_bytes()).chain(*v) {
                    put_varint(&mut r, t.len() as u64);
                    r.extend_from_slice(t);
                }
            }
            r
        };
        let long = vec![5; 100_000];
        let log = std::fs::read_dir(&dir).unwrap().flatten().map(|f| f.path()).find(|p| p.extension().is_some_and(|e| e == "log")).unwrap();
        write_log(&log, &[batch(2, &[("a", Some(b"new")), ("b", None)]), batch(4, &[("d", Some(&long))]), batch(5, &[("c", Some(b"lost"))])]).unwrap();
        let bytes = std::fs::read(&log).unwrap();
        std::fs::write(&log, &bytes[..bytes.len() - 2]).unwrap();
        let db = Db::read(&dir, &mut quiet()).unwrap();
        let get = |k: &str| db.get(k.as_bytes(), &mut Cache::default()).unwrap();
        assert_eq!((get("a"), get("b"), get("c"), get("d")), (Some(b"new".to_vec()), None, Some(b"old".to_vec()), Some(long)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
