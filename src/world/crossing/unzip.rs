//! Unpacks a world in one file (`.mcworld`, `.zip`).

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

fn wrong(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("is no zip file that can be read ({what})"))
}

fn num(b: &[u8], at: usize, len: usize) -> io::Result<u64> {
    let b = b.get(at..at + len).ok_or_else(|| wrong("it is cut off"))?;
    Ok(b.iter().rev().fold(0, |n, b| n << 8 | *b as u64))
}

/// A file in it, as the list at its end has it.
struct Entry {
    name: PathBuf,
    method: u64,
    packed: u64,
    size: u64,
    crc: u32,
    /// Where it begins.
    at: u64,
}

/// A name that stays inside the folder it is unpacked into; None for folders and all others.
fn inside(name: &str) -> Option<PathBuf> {
    let name = name.replace('\\', "/");
    if name.ends_with('/') || name.contains(':') {
        return None;
    }
    let path = PathBuf::from(name);
    path.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)).then_some(path)
}

fn list(f: &mut File) -> io::Result<Vec<Entry>> {
    let len = f.seek(SeekFrom::End(0))?;
    let tail = len.min(66_000);
    f.seek(SeekFrom::Start(len - tail))?;
    let mut end = vec![0; tail as usize];
    f.read_exact(&mut end)?;
    let at = end.windows(4).rposition(|w| w == b"PK\x05\x06").ok_or_else(|| wrong("it has no list of its files"))?;
    let (mut size, mut start) = (num(&end, at + 12, 4)?, num(&end, at + 16, 4)?);
    // A large one says so in a record before it.
    if let Some(far) = at.checked_sub(20).filter(|a| end[*a..].starts_with(b"PK\x06\x07")) {
        let mut more = [0; 56];
        f.seek(SeekFrom::Start(num(&end, far + 8, 8)?))?;
        f.read_exact(&mut more)?;
        if more.starts_with(b"PK\x06\x06") {
            (size, start) = (num(&more, 40, 8)?, num(&more, 48, 8)?);
        }
    }
    if start.checked_add(size).is_none_or(|e| e > len) {
        return Err(wrong("the list of its files is not where it should be"));
    }
    f.seek(SeekFrom::Start(start))?;
    let mut all = vec![0; size as usize];
    f.read_exact(&mut all)?;
    let mut out = Vec::new();
    let mut b = &all[..];
    while b.starts_with(b"PK\x01\x02") {
        let [name, extra, note] = [num(b, 28, 2)?, num(b, 30, 2)?, num(b, 32, 2)?].map(|n| n as usize);
        let raw = b.get(46..46 + name).ok_or_else(|| wrong("it is cut off"))?;
        let mut e = Entry { name: PathBuf::new(), method: num(b, 10, 2)?, crc: num(b, 16, 4)? as u32, packed: num(b, 20, 4)?, size: num(b, 24, 4)?, at: num(b, 42, 4)? };
        let mut x = b.get(46 + name..46 + name + extra).unwrap_or(&[]);
        while x.len() >= 4 {
            let (id, len) = (num(x, 0, 2)?, num(x, 2, 2)? as usize);
            let mut own = x.get(4..4 + len).unwrap_or(&[]);
            if id == 1 {
                for v in [&mut e.size, &mut e.packed, &mut e.at] {
                    if *v == u32::MAX as u64 && own.len() >= 8 {
                        *v = num(own, 0, 8)?;
                        own = &own[8..];
                    }
                }
            }
            x = x.get(4 + len..).unwrap_or(&[]);
        }
        if let Some(name) = inside(&String::from_utf8_lossy(raw)) {
            e.name = name;
            out.push(e);
        }
        b = b.get(46 + name + extra + note..).unwrap_or(&[]);
    }
    Ok(out)
}

/// Unpacks all of `zip` into the folder `to`.
pub fn unpack(zip: &Path, to: &Path) -> io::Result<()> {
    let mut f = File::open(zip)?;
    for e in list(&mut f)? {
        let mut head = [0; 30];
        f.seek(SeekFrom::Start(e.at))?;
        f.read_exact(&mut head)?;
        if !head.starts_with(b"PK\x03\x04") {
            return Err(wrong("a file is not where it should be"));
        }
        f.seek(SeekFrom::Current((num(&head, 26, 2)? + num(&head, 28, 2)?) as i64))?;
        let from = BufReader::with_capacity(1 << 16, (&mut f).take(e.packed));
        let mut from: Box<dyn Read> = match e.method {
            0 => Box::new(from),
            8 => Box::new(flate2::bufread::DeflateDecoder::new(from)),
            n => return Err(wrong(&format!("{} is packed in way {n}", e.name.display()))),
        };
        let path = to.join(&e.name);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut sum = flate2::Crc::new();
        let mut out = File::create(&path)?;
        let mut buf = vec![0; 1 << 16];
        loop {
            let n = from.read(&mut buf)?;
            if n == 0 {
                break;
            }
            sum.update(&buf[..n]);
            io::Write::write_all(&mut out, &buf[..n])?;
        }
        if sum.sum() != e.crc || sum.amount() != e.size as u32 {
            return Err(wrong(&format!("{} is damaged", e.name.display())));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zip_is_unpacked_and_nothing_leaves_its_folder() {
        let dir = std::env::temp_dir().join(format!("flint-unzip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut z = crate::plugin::zip::Zip::new();
        let long = b"some bytes, some bytes, some bytes".repeat(5000);
        z.file("db/000001.ldb", &long);
        z.file("level.dat", b"x");
        std::fs::write(dir.join("a.mcworld"), z.finish()).unwrap();
        unpack(&dir.join("a.mcworld"), &dir.join("out")).unwrap();
        assert_eq!(std::fs::read(dir.join("out/db/000001.ldb")).unwrap(), long);
        assert_eq!(std::fs::read(dir.join("out/level.dat")).unwrap(), b"x");
        for bad in ["../x", "/etc/x", "a/../../x", "c:\\x", "..\\x"] {
            assert_eq!(inside(bad), None, "{bad}");
        }
        std::fs::write(dir.join("b.zip"), b"PK nothing").unwrap();
        assert!(unpack(&dir.join("b.zip"), &dir.join("out")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
