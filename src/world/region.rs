//! Anvil region files (`r.X.Z.mca`): 32x32 chunks, 4 KiB sectors, compressed NBT.
//!
//! Compatible with vanilla: reads zlib (2), gzip (1), uncompressed (3) and LZ4 (4) is
//! rejected with an error; external `.mcc` files for oversized chunks are supported.
//! Writes zlib, like vanilla's default.

use flate2::read::{GzDecoder, ZlibDecoder};
use flate2::{Compression, write::ZlibEncoder};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const SECTOR: u64 = 4096;
const EXTERNAL: u8 = 0x80;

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

    /// Uncompressed NBT bytes of a chunk, if present.
    pub fn read(&mut self, x: i32, z: i32) -> io::Result<Option<Vec<u8>>> {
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
        let data: Vec<u8> = if kind & EXTERNAL != 0 {
            std::fs::read(self.external_path(x, z))?
        } else {
            buf[5..4 + len].to_vec()
        };
        let mut out = Vec::with_capacity(data.len() * 4);
        match kind & !EXTERNAL {
            1 => {
                GzDecoder::new(&data[..]).read_to_end(&mut out)?;
            }
            2 => {
                ZlibDecoder::new(&data[..]).read_to_end(&mut out)?;
            }
            3 => out = data,
            4 => return Err(io::Error::new(io::ErrorKind::Unsupported, "LZ4 region compression is not supported yet")),
            _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "unknown chunk compression")),
        }
        Ok(Some(out))
    }

    fn external_path(&self, x: i32, z: i32) -> PathBuf {
        self.path.with_file_name(format!("c.{x}.{z}.mcc"))
    }

    /// Store a chunk's uncompressed NBT bytes.
    pub fn write(&mut self, x: i32, z: i32, nbt: &[u8]) -> io::Result<()> {
        let mut enc = ZlibEncoder::new(Vec::with_capacity(nbt.len() / 3), Compression::new(4));
        enc.write_all(nbt)?;
        let data = enc.finish()?;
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
            (Vec::new(), 2 | EXTERNAL)
        } else {
            let _ = std::fs::remove_file(self.external_path(x, z));
            (data, 2)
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
        Ok(())
    }

    pub fn sync(&mut self) -> io::Result<()> {
        self.file.sync_data()
    }
}

/// Open region files of one dimension directory (`.../region`).
pub struct RegionStore {
    dir: PathBuf,
    open: HashMap<(i32, i32), RegionFile>,
}

impl RegionStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, open: HashMap::new() }
    }

    fn region(&mut self, cx: i32, cz: i32, create: bool) -> io::Result<Option<&mut RegionFile>> {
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

    pub fn read(&mut self, cx: i32, cz: i32) -> io::Result<Option<Vec<u8>>> {
        match self.region(cx, cz, false)? {
            Some(r) => r.read(cx, cz),
            None => Ok(None),
        }
    }

    pub fn write(&mut self, cx: i32, cz: i32, nbt: &[u8]) -> io::Result<()> {
        self.region(cx, cz, true)?.expect("created").write(cx, cz, nbt)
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
}
