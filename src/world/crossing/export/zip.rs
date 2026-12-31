//! A `.mcworld` file: a zip of the world's folder.

use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// What zip files without extensions can hold, which are the ones every game reads.
const MOST: u64 = u32::MAX as u64;

fn files(dir: &Path, within: &str, out: &mut Vec<(PathBuf, String)>) -> io::Result<()> {
    let mut all: Vec<_> = std::fs::read_dir(dir)?.collect::<io::Result<_>>()?;
    all.sort_by_key(|f| f.file_name());
    for f in all {
        let name = format!("{within}{}", f.file_name().to_string_lossy());
        if f.file_type()?.is_dir() {
            files(&f.path(), &format!("{name}/"), out)?;
        } else {
            out.push((f.path(), name));
        }
    }
    Ok(())
}

/// Packs what is in `dir`. (The database has its blocks packed already: its files are put in as they are.)
pub fn pack(dir: &Path, to: &Path) -> io::Result<()> {
    let too_big = || io::Error::new(io::ErrorKind::FileTooLarge, "the world is larger than a .mcworld file can be (4 GB). Name a folder instead");
    let mut all = Vec::new();
    files(dir, "", &mut all)?;
    let mut out = BufWriter::with_capacity(1 << 20, File::create(to)?);
    let (mut at, mut list) = (0u64, Vec::new());
    let mut buf = vec![0; 1 << 20];
    for (path, name) in &all {
        let start = at;
        // The head of an entry; its sum and its size are put in when they are known.
        let head = |crc: u32, size: u32| {
            let mut h = Vec::new();
            for v in [20u16, 0x800, 0, 0, 0x21] {
                h.extend(v.to_le_bytes());
            }
            for v in [crc, size, size] {
                h.extend(v.to_le_bytes());
            }
            h.extend((name.len() as u16).to_le_bytes());
            h.extend(0u16.to_le_bytes());
            h
        };
        out.write_all(b"PK\x03\x04")?;
        out.write_all(&head(0, 0))?;
        out.write_all(name.as_bytes())?;
        let (mut sum, mut size) = (flate2::Crc::new(), 0u64);
        let mut file = File::open(path)?;
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            sum.update(&buf[..n]);
            out.write_all(&buf[..n])?;
            size += n as u64;
        }
        at = start + 30 + name.len() as u64 + size;
        if at >= MOST || all.len() > 60_000 {
            return Err(too_big());
        }
        let h = head(sum.sum(), size as u32);
        out.seek(SeekFrom::Start(start + 4))?;
        out.write_all(&h)?;
        out.seek(SeekFrom::Start(at))?;
        list.extend(b"PK\x01\x02");
        list.extend(20u16.to_le_bytes());
        list.extend(&h);
        list.extend([0; 10]);
        list.extend((start as u32).to_le_bytes());
        list.extend(name.as_bytes());
    }
    if at + list.len() as u64 >= MOST {
        return Err(too_big());
    }
    out.write_all(&list)?;
    out.write_all(b"PK\x05\x06\0\0\0\0")?;
    for _ in 0..2 {
        out.write_all(&(all.len() as u16).to_le_bytes())?;
    }
    out.write_all(&(list.len() as u32).to_le_bytes())?;
    out.write_all(&(at as u32).to_le_bytes())?;
    out.write_all(&[0, 0])?;
    out.into_inner().map_err(|e| e.into_error())?.sync_all()
}
