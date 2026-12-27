//! Files of Bedrock's own packs, which Mojang publishes for people who make packs: what a pack for Java's game or a plugin
//! changes of the game's own is laid over them. And its pictures, of which some are TGA files.

use super::moving;
use crate::skin::image::Image;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// The larger side a TGA picture can have here.
const LARGEST: u32 = 1024;

/// Mojang could not be asked for a file.
static AWAY: AtomicBool = AtomicBool::new(false);

/// A file of Bedrock's own resource pack. When Mojang cannot be reached, nobody is made to wait for it again and again:
/// what is missing then comes with the next start.
pub fn game_file(path: &str) -> Option<Vec<u8>> {
    const FOLDERS: [&str; 5] = ["biomes/", "fogs/", "textures/", "sounds/", "texts/"];
    let fine = |b: u8| b.is_ascii_alphanumeric() || b"/_-.".contains(&b);
    let named = path.len() <= 200
        && path.bytes().all(fine)
        && !path.contains("..")
        && (FOLDERS.iter().any(|f| path.starts_with(f)) || ["blocks.json", "sounds.json", "biomes_client.json"].contains(&path));
    if !named {
        return None;
    }
    let found = crate::vanilla::bedrock::file(&format!("resource_pack/{path}"), !AWAY.load(Relaxed));
    found.unwrap_or_else(|why| {
        if !AWAY.swap(true, Relaxed) {
            log::warn!("a pack or a plugin changes files of the game's that are not there yet, they are looked for again at the next start: {why}");
        }
        None
    })
}

/// What is in a PNG or TGA file.
pub fn image(bytes: &[u8]) -> Result<Image, String> {
    if bytes.starts_with(b"\x89PNG") {
        Image::decode_png_within(bytes, moving::MAX_HEIGHT)
    } else {
        targa(bytes).ok_or_else(|| "it is no PNG or TGA file".into())
    }
}

/// A Truevision TGA file, which Bedrock takes as well: plain or run-length encoded, with 8 to 32 bits a pixel.
fn targa(d: &[u8]) -> Option<Image> {
    let u16_at = |i: usize| Some(u16::from_le_bytes([*d.get(i)?, *d.get(i + 1)?]) as usize);
    let (kind, map) = (*d.get(2)?, *d.get(1)? == 1);
    let (first, colours, map_bits) = (u16_at(3)?, u16_at(5)?, *d.get(7)? as usize);
    let (w, h, bits, about) = (u16_at(12)?, u16_at(14)?, *d.get(16)? as usize, *d.get(17)?);
    if w == 0 || h == 0 || w.max(h) > LARGEST as usize || !matches!(bits, 8 | 15 | 16 | 24 | 32) {
        return None;
    }
    let colour = |p: &[u8], bits: usize| -> Option<[u8; 4]> {
        Some(match bits {
            8 => [p[0], p[0], p[0], 255],
            15 | 16 => {
                let v = u16::from_le_bytes([p[0], p[1]]);
                let five = |s: u32| ((v >> s & 31) as u32 * 255 / 31) as u8;
                [five(10), five(5), five(0), if bits == 16 && about & 15 == 1 && v >> 15 == 0 { 0 } else { 255 }]
            }
            24 => [p[2], p[1], p[0], 255],
            32 => [p[2], p[1], p[0], p[3]],
            _ => return None,
        })
    };
    let mut at = 18 + *d.first()? as usize;
    let table = d.get(at..)?;
    let map_size = map_bits.div_ceil(8);
    if map {
        at += colours * map_size;
    }
    let size = bits.div_ceil(8);
    let one = |p: &[u8]| -> Option<[u8; 4]> {
        if kind & 7 != 1 {
            return colour(p, bits);
        }
        let n = if size == 2 { u16::from_le_bytes([p[0], p[1]]) as usize } else { p[0] as usize };
        let i = n.checked_sub(first)? * map_size;
        colour(table.get(i..i + map_size)?, map_bits)
    };
    let all = w * h;
    let mut pixels = Vec::with_capacity(all);
    match kind {
        1..=3 => {
            for p in d.get(at..at + all * size)?.chunks_exact(size) {
                pixels.push(one(p)?);
            }
        }
        9..=11 => {
            while pixels.len() < all {
                let head = *d.get(at)? as usize;
                let n = (head & 127) + 1;
                at += 1;
                if head & 128 != 0 {
                    let p = one(d.get(at..at + size)?)?;
                    pixels.extend(std::iter::repeat_n(p, n));
                    at += size;
                } else {
                    for p in d.get(at..at + n * size)?.chunks_exact(size) {
                        pixels.push(one(p)?);
                    }
                    at += n * size;
                }
            }
            pixels.truncate(all);
        }
        _ => return None,
    }
    let mut out = Image::new(w as u32, h as u32);
    for (i, p) in pixels.into_iter().enumerate() {
        let (x, y) = (i % w, i / w);
        let x = if about & 16 != 0 { w - 1 - x } else { x };
        let y = if about & 32 != 0 { y } else { h - 1 - y };
        out.set(x as u32, y as u32, p);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nobody asks Mojang for what is no file of a resource pack, wherever a pack's words may lead.
    #[test]
    fn only_files_of_the_resource_pack_are_the_games() {
        for path in ["", "../x.json", "textures/../../x.png", "manifest.json", "https://example.com/textures/a.png", "textures/a b.png", "textures/ä.png"] {
            assert_eq!(game_file(path), None, "{path}");
        }
    }

    #[test]
    fn targa_files_are_read() {
        // Two by two: red, green below blue, a clear one. (From the lower left, blue first.)
        let head = |kind: u8, bits: u8, about: u8| [&[0, 0, kind, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 2, 0, bits, about][..]].concat();
        let rows = [[0, 0, 255, 255], [0, 255, 0, 255], [255, 0, 0, 255], [0, 0, 0, 0]].concat();
        let plain = targa(&[head(2, 32, 8), rows.clone()].concat()).unwrap();
        let all = |i: &Image| [i.get(0, 1), i.get(1, 1), i.get(0, 0), i.get(1, 0)];
        let wanted = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [0; 4]];
        assert_eq!(all(&plain), wanted);
        // The same in runs: two single ones, then two of the same.
        let runs = targa(&[head(10, 24, 32), vec![1, 0, 0, 255, 0, 255, 0, 129, 255, 0, 0]].concat()).unwrap();
        assert_eq!((runs.get(0, 0), runs.get(1, 0), runs.get(0, 1), runs.get(1, 1)), ([255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [0, 0, 255, 255]));
        // Cut short, or with a size nobody has: no picture, and no harm.
        for cut in 0..18 + rows.len() {
            assert!(targa(&[head(2, 32, 8), rows.clone()].concat()[..cut]).is_none(), "{cut}");
        }
        assert!(targa(&[255; 40]).is_none());
    }
}
