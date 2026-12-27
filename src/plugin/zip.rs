//! A small zip writer for the resource packs Flint builds from plugin content.
//!
//! The same input always gives the same bytes (fixed timestamps, entries in the order
//! they are added), so a pack's hash only changes when its content does and clients keep
//! using the copy they already downloaded.

use super::earlier_pack::Earlier;
use crate::skin::image::Image;
use flate2::Compression;
use flate2::write::DeflateEncoder;
use std::borrow::Cow;
use std::io::Write;

/// 1980-01-01 00:00:00, the earliest time a zip can name.
const DOS_TIME: u16 = 0;
const DOS_DATE: u16 = 0x21;

/// What one file adds to `Zip::means`.
fn meaning(name: &str, data: &[u8]) -> u64 {
    let mut path = name.strip_prefix("assets/").unwrap_or_default().split('/');
    let data = match path.nth(1) {
        Some("blockstates" | "font" | "sounds.json") => data,
        Some("items" | "equipment") => &[],
        _ => return 0,
    };
    let fold = |h: u64, bytes: &[u8]| bytes.iter().fold(h, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    fold(fold(fold(0xcbf2_9ce4_8422_2325, name.as_bytes()), &[0]), data)
}

#[derive(Default)]
pub struct Zip {
    out: Vec<u8>,
    central: Vec<u8>,
    count: u16,
    /// Folders already written (packs name the folders of their files, as zip tools do).
    dirs: Vec<String>,
    files: std::collections::BTreeSet<String>,
    /// For a pack that older Java clients read as well.
    pub earlier: Option<Earlier>,
    means: u64,
}

impl Zip {
    pub fn new() -> Zip {
        Zip::default()
    }

    /// A pack for Java's game in all versions that may join.
    pub fn for_java() -> Zip {
        Zip { earlier: Some(Earlier::default()), ..Zip::default() }
    }

    /// Add a picture of a block or an item for Java's game, sized so that it halves well.
    pub fn picture(&mut self, name: &str, png: &[u8]) {
        self.file(name, &halves_well(png));
    }

    /// Add a file, with its folders. Text shrinks under deflate; data that does not
    /// (PNG is compressed already) is stored as it is.
    pub fn file(&mut self, name: &str, data: &[u8]) {
        match self.earlier.as_mut().and_then(|e| e.file(name, data)) {
            Some(files) => files.iter().for_each(|(name, data)| self.put(name, data)),
            None => self.put(name, data),
        }
    }

    fn put(&mut self, name: &str, data: &[u8]) {
        // (Which of two of one name counts is up to who reads the pack.)
        if !self.files.insert(name.to_string()) {
            debug_assert!(false, "a pack has two files {name}");
            return;
        }
        self.means = self.means.wrapping_add(meaning(name, data));
        let mut at = 0;
        while let Some(i) = name[at..].find('/') {
            at += i + 1;
            let dir = &name[..at];
            if !self.dirs.iter().any(|d| d == dir) {
                self.dirs.push(dir.to_string());
                self.entry(dir, &[], &[], 0, 0x10);
            }
        }
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::new(9));
        let packed = enc.write_all(data).ok().and_then(|_| enc.finish().ok()).filter(|p| p.len() < data.len());
        match packed {
            Some(p) => self.entry(name, data, &p, 8, 0),
            None => self.entry(name, data, data, 0, 0),
        }
    }

    /// What it says that a game cannot see for itself: which states are which blocks and which
    /// characters which pictures, what sounds there are, and the names of the items. (Not what
    /// any of that looks like.) The order of the files does not matter.
    pub fn means(&self) -> u64 {
        self.means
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
/// The picture, with sides that are multiples of 16. Java's game draws what is far away from ever
/// smaller copies of all its pictures of blocks at once, and makes no smaller ones than the picture
/// that can be halved the fewest times has: with one of 8x8 or 20x20 the whole world flickers in
/// the distance.
fn halves_well(png: &[u8]) -> Cow<'_, [u8]> {
    let size = super::content::png_size(png).filter(|(w, h)| (w | h).trailing_zeros() < 4 && *w.min(h) > 0);
    let Some((w, h)) = size else { return Cow::Borrowed(png) };
    let by = 16 >> (w | h).trailing_zeros();
    // (Each pixel becomes several; a large picture gets a few more instead.)
    // (A column of pictures, of those that move, stays as many times as high as it is wide.)
    let column = h % w == 0;
    let largest = if column { w } else { w.max(h) };
    let side = |n: u32| if largest.saturating_mul(by) <= 256 { n * by } else { n.next_multiple_of(16) };
    let to = [side(w), if column { side(w) * (h / w) } else { side(h) }];
    Image::decode_png_within(png, 4096).map_or(Cow::Borrowed(png), |image| Cow::Owned(image.scaled(to[0], to[1]).encode_png()))
}

#[cfg(test)]
pub fn read(zip: &crate::memory::Cold) -> Vec<(String, Vec<u8>)> {
    use std::io::Read;
    let zip = zip.read().unwrap();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_halve_well() {
        let mut spots = Image::new(8, 8);
        spots.set(3, 5, [200, 10, 20, 255]);
        let size = |w: u32, h: u32| {
            let png = Image::new(w, h).encode_png();
            super::super::content::png_size(&halves_well(&png)).unwrap()
        };
        assert_eq!([size(16, 16), size(128, 128), size(48, 16)], [(16, 16), (128, 128), (48, 16)], "as they are");
        assert_eq!([size(1, 1), size(8, 8), size(20, 20), size(24, 24)], [(16, 16), (16, 16), (80, 80), (48, 48)]);
        assert_eq!([size(100, 100), size(511, 511)], [(112, 112), (512, 512)]);
        assert_eq!([size(20, 200), size(24, 72), size(100, 300)], [(80, 800), (48, 144), (112, 336)], "columns");
        let png = spots.encode_png();
        let larger = Image::decode_png(&halves_well(&png)).unwrap();
        assert_eq!([(6, 10), (7, 11), (8, 10), (5, 11)].map(|(x, y)| larger.get(x, y)[0]), [200, 200, 0, 0]);
        assert_eq!(*halves_well(b"no picture"), *b"no picture");
    }
}
