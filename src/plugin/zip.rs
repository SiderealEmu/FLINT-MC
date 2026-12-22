//! A small zip writer for the resource packs Flint builds from plugin content.
//!
//! The same input always gives the same bytes (fixed timestamps, entries in the order
//! they are added), so a pack's hash only changes when its content does and clients keep
//! using the copy they already downloaded.

use flate2::Compression;
use flate2::write::DeflateEncoder;
use std::io::Write;

/// 1980-01-01 00:00:00, the earliest time a zip can name.
const DOS_TIME: u16 = 0;
const DOS_DATE: u16 = 0x21;

#[derive(Default)]
pub struct Zip {
    out: Vec<u8>,
    central: Vec<u8>,
    count: u16,
    /// Folders already written (packs name the folders of their files, as zip tools do).
    dirs: Vec<String>,
    files: std::collections::BTreeSet<String>,
}

impl Zip {
    pub fn new() -> Zip {
        Zip::default()
    }

    /// Add a file, with its folders. Text shrinks under deflate; data that does not
    /// (PNG is compressed already) is stored as it is.
    pub fn file(&mut self, name: &str, data: &[u8]) {
        let mut at = 0;
        while let Some(i) = name[at..].find('/') {
            at += i + 1;
            let dir = &name[..at];
            if !self.dirs.iter().any(|d| d == dir) {
                self.dirs.push(dir.to_string());
                self.entry(dir, &[], &[], 0, 0x10);
            }
        }
        self.files.insert(name.to_string());
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::new(9));
        let packed = enc.write_all(data).ok().and_then(|_| enc.finish().ok()).filter(|p| p.len() < data.len());
        match packed {
            Some(p) => self.entry(name, data, &p, 8, 0),
            None => self.entry(name, data, data, 0, 0),
        }
    }

    /// The paths of the files in it so far.
    pub fn files(&self) -> &std::collections::BTreeSet<String> {
        &self.files
    }

    fn entry(&mut self, name: &str, data: &[u8], stored: &[u8], method: u16, attrs: u32) {
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let offset = self.out.len() as u32;
        let head = |b: &mut Vec<u8>| {
            b.extend_from_slice(&20u16.to_le_bytes()); // version needed: 2.0
            b.extend_from_slice(&0u16.to_le_bytes()); // flags
            b.extend_from_slice(&method.to_le_bytes());
            b.extend_from_slice(&DOS_TIME.to_le_bytes());
            b.extend_from_slice(&DOS_DATE.to_le_bytes());
            b.extend_from_slice(&crc.sum().to_le_bytes());
            b.extend_from_slice(&(stored.len() as u32).to_le_bytes());
            b.extend_from_slice(&(data.len() as u32).to_le_bytes());
            b.extend_from_slice(&(name.len() as u16).to_le_bytes());
            b.extend_from_slice(&0u16.to_le_bytes()); // extra field
        };
        self.out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        head(&mut self.out);
        self.out.extend_from_slice(name.as_bytes());
        self.out.extend_from_slice(stored);

        self.central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        self.central.extend_from_slice(&20u16.to_le_bytes()); // made by: 2.0, FAT attributes
        head(&mut self.central);
        self.central.extend_from_slice(&0u16.to_le_bytes()); // comment
        self.central.extend_from_slice(&0u16.to_le_bytes()); // disk
        self.central.extend_from_slice(&0u16.to_le_bytes()); // internal attributes
        self.central.extend_from_slice(&attrs.to_le_bytes());
        self.central.extend_from_slice(&offset.to_le_bytes());
        self.central.extend_from_slice(name.as_bytes());
        self.count += 1;
    }

    pub fn finish(mut self) -> Vec<u8> {
        let start = self.out.len() as u32;
        self.out.extend_from_slice(&self.central);
        self.out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        self.out.extend_from_slice(&[0; 4]); // this disk, directory's disk
        self.out.extend_from_slice(&self.count.to_le_bytes());
        self.out.extend_from_slice(&self.count.to_le_bytes());
        self.out.extend_from_slice(&(self.central.len() as u32).to_le_bytes());
        self.out.extend_from_slice(&start.to_le_bytes());
        self.out.extend_from_slice(&0u16.to_le_bytes()); // comment
        self.out
    }
}

/// Read a zip made by [`Zip`] back: each file's name and content (tests, and checking a
/// pack before it is sent).
#[cfg(test)]
pub fn read(zip: &[u8]) -> Vec<(String, Vec<u8>)> {
    use std::io::Read;
    let u16_at = |i: usize| u16::from_le_bytes([zip[i], zip[i + 1]]) as usize;
    let u32_at = |i: usize| u32::from_le_bytes([zip[i], zip[i + 1], zip[i + 2], zip[i + 3]]) as usize;
    let end = zip.len() - 22;
    assert_eq!(u32_at(end), 0x0605_4b50, "end of central directory");
    let (count, mut at) = (u16_at(end + 10), u32_at(end + 16));
    let mut out = Vec::new();
    for _ in 0..count {
        assert_eq!(u32_at(at), 0x0201_4b50, "central header");
        let (method, crc, packed, size, name_len) = (u16_at(at + 10), u32_at(at + 16), u32_at(at + 20), u32_at(at + 24), u16_at(at + 28));
        let local = u32_at(at + 42);
        let name = String::from_utf8(zip[at + 46..at + 46 + name_len].to_vec()).unwrap();
        at += 46 + name_len;
        assert_eq!(u32_at(local), 0x0403_4b50, "local header");
        let body = local + 30 + u16_at(local + 26) + u16_at(local + 28);
        let raw = &zip[body..body + packed];
        let data = match method {
            0 => raw.to_vec(),
            8 => {
                let mut v = Vec::new();
                flate2::read::DeflateDecoder::new(raw).read_to_end(&mut v).unwrap();
                v
            }
            m => panic!("zip method {m}"),
        };
        assert_eq!(data.len(), size, "{name}: size");
        let mut c = flate2::Crc::new();
        c.update(&data);
        assert_eq!(c.sum() as usize, crc, "{name}: checksum");
        if !name.ends_with('/') {
            out.push((name, data));
        }
    }
    out
}
