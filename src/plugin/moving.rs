//! Pictures of blocks and models that move (`custom-block.moves`). A plugin hands in a column: square pictures below one
//! another in one PNG, as Java's resource packs have them. Whoever looks at a picture here (what colour its cracks have,
//! what a button shows) wants one, so the column is cut to its first picture at once, and that PNG carries the column and
//! how it moves along, in a chunk of its own that everything else passes over. Only what writes the packs looks for it.

use super::{Content, PictureMoves};
use crate::skin::image::Image;
use serde_json::{Map, Value as Json, json};
use std::borrow::Cow;

/// The chunk's name: nobody has to know it (`f`), it is no public one (`l`), and it may be copied (`v`).
const CHUNK: &[u8; 4] = b"flMv";
/// Where it stands: right behind the PNG's head.
const HEAD: usize = 33;
/// Pictures in a column, and how high it may be in all: what phones still take as one picture.
pub const MAX_PICTURES: u32 = 64;
pub const MAX_HEIGHT: u32 = 4096;
const MAX_ORDER: usize = 256;
const MAX_TICKS: u16 = 1200;

/// A picture that moves.
#[derive(Clone, Debug, PartialEq)]
pub struct Moving<'a> {
    pub ticks: u16,
    pub blend: bool,
    /// Empty: from top to bottom.
    order: Vec<u16>,
    /// The PNG with all of them.
    pub column: &'a [u8],
}

/// What is wrong with what a plugin says of how its pictures move.
pub fn problem(moves: Option<&PictureMoves>) -> Option<String> {
    let m = moves?;
    if !(1..=MAX_TICKS).contains(&m.ticks) {
        return Some(format!("its pictures move every {} ticks: it must be 1 to {MAX_TICKS}", m.ticks));
    }
    (m.order.len() > MAX_ORDER).then(|| format!("its pictures come in an order of {} steps, more than {MAX_ORDER}", m.order.len()))
}

/// Cuts every column among the pictures of a plugin's blocks and models to its first picture. What cannot be cut stays as it
/// is, and is refused like any other picture that is not square.
pub fn cut(id: &str, c: &mut Content, notes: &mut Vec<String>) {
    let mut one = |what: &str, png: &mut Vec<u8>, moves: &PictureMoves| match with_column(png, moves) {
        None => {}
        Some(Ok(first)) => *png = first,
        Some(Err(why)) => notes.push(format!("{id}: {what}: a picture that moves {why}")),
    };
    for b in &mut c.blocks {
        let Some(moves) = b.moves.as_ref().filter(|m| problem(Some(m)).is_none()) else { continue };
        let what = format!("the block {}", b.name);
        let values = b.properties.iter_mut().flat_map(|p| &mut p.values);
        let of_values = values.flat_map(|v| [&mut v.texture, &mut v.top, &mut v.bottom, &mut v.front, &mut v.back, &mut v.left, &mut v.right]);
        let sides = [&mut b.top, &mut b.bottom, &mut b.front, &mut b.back, &mut b.left, &mut b.right];
        for png in sides.into_iter().chain(of_values).flatten().chain([&mut b.texture]) {
            one(&what, png, moves);
        }
    }
    for m in &mut c.models {
        let Some(moves) = m.moves.as_ref().filter(|m| problem(Some(m)).is_none()) else { continue };
        let what = format!("the model {}", m.name);
        m.textures.iter_mut().for_each(|(_, png)| one(&what, png, moves));
    }
}

/// The first picture of a column, with the column in it. None for what is no column.
pub(super) fn with_column(png: &[u8], moves: &PictureMoves) -> Option<Result<Vec<u8>, String>> {
    let (w, h) = super::content::png_size(png).filter(|(w, h)| *w > 0 && h > w)?;
    let made = || {
        if h % w != 0 {
            return Err(format!("is {w}x{h}: it must be a column of square pictures"));
        }
        let count = h / w;
        if count > MAX_PICTURES || h > MAX_HEIGHT {
            return Err(format!("is {w}x{h}: at most {MAX_PICTURES} pictures and {MAX_HEIGHT} pixels are allowed one below the other"));
        }
        if let Some(n) = moves.order.iter().find(|n| **n as u32 >= count) {
            return Err(format!("has {count} pictures, and its order names number {n} (the first is 0)"));
        }
        let all = Image::decode_png_within(png, MAX_HEIGHT).map_err(|e| format!("cannot be read: {e}"))?;
        let first = moves.order.first().map_or(0, |n| *n as usize) * (w * w * 4) as usize;
        let first = Image { w, h: w, rgba: all.rgba[first..first + (w * w * 4) as usize].to_vec() }.encode_png();
        Ok(carry(&first, png, moves))
    };
    Some(made())
}

/// The PNG `first`, with a column in it that takes its place where pictures move.
pub fn carry(first: &[u8], column: &[u8], moves: &PictureMoves) -> Vec<u8> {
    let mut body = Vec::with_capacity(column.len() + moves.order.len() * 2 + 5);
    body.extend(moves.ticks.to_be_bytes());
    body.push(moves.blend as u8);
    body.extend((moves.order.len() as u16).to_be_bytes());
    moves.order.iter().for_each(|n| body.extend(n.to_be_bytes()));
    body.extend(column);
    let mut sum = flate2::Crc::new();
    sum.update(CHUNK);
    sum.update(&body);
    let size = (body.len() as u32).to_be_bytes();
    [&first[..HEAD], &size, CHUNK, &body, &sum.sum().to_be_bytes(), &first[HEAD..]].concat()
}

/// How a picture moves, if it does.
pub fn of(png: &[u8]) -> Option<Moving<'_>> {
    let (size, rest) = png.get(HEAD..)?.split_first_chunk::<4>()?;
    let body = rest.strip_prefix(CHUNK)?.get(..u32::from_be_bytes(*size) as usize)?;
    let ([a, b, blend, c, d], rest) = body.split_first_chunk::<5>()?;
    let (order, column) = rest.split_at_checked(u16::from_be_bytes([*c, *d]) as usize * 2)?;
    let order = order.chunks_exact(2).map(|n| u16::from_be_bytes([n[0], n[1]])).collect();
    Some(Moving { ticks: u16::from_be_bytes([*a, *b]), blend: *blend != 0, order, column })
}

/// The picture alone, without what it carries.
pub fn still(png: &[u8]) -> Cow<'_, [u8]> {
    let Some(size) = of(png).map(|_| u32::from_be_bytes([png[HEAD], png[HEAD + 1], png[HEAD + 2], png[HEAD + 3]]) as usize) else {
        return Cow::Borrowed(png);
    };
    Cow::Owned([&png[..HEAD], &png[(HEAD + 12 + size).min(png.len())..]].concat())
}

impl Moving<'_> {
    /// The pictures one after the other, by their numbers in the column.
    pub fn steps(&self) -> Vec<u32> {
        if self.order.is_empty() {
            let (w, h) = super::content::png_size(self.column).unwrap_or((1, 1));
            return (0..h / w.max(1)).collect();
        }
        self.order.iter().map(|n| *n as u32).collect()
    }

    /// All its pictures, by their numbers.
    pub fn pictures(&self) -> Vec<Image> {
        let Ok(all) = Image::decode_png_within(self.column, MAX_HEIGHT) else { return Vec::new() };
        let size = (all.w * all.w * 4) as usize;
        all.rgba.chunks_exact(size).map(|one| Image { w: all.w, h: all.w, rgba: one.to_vec() }).collect()
    }
}

/// Adds a picture of a block to Java's pack, and beside it how it moves.
pub fn java(zip: &mut super::zip::Zip, name: &str, png: &[u8]) {
    let Some(m) = of(png) else { return zip.picture(name, png) };
    zip.picture(name, m.column);
    let mut how = json!({ "frametime": m.ticks, "interpolate": m.blend });
    if !m.order.is_empty() {
        how["frames"] = json!(m.order);
    }
    zip.file(&format!("{name}.mcmeta"), json!({ "animation": how }).to_string().as_bytes());
}

/// What Bedrock's pack says of the pictures of blocks: which file is behind each name, and which of them move.
#[derive(Default)]
pub struct Tiles {
    pub named: Map<String, Json>,
    /// Those that move, as Bedrock's own list has them.
    pub moving: Vec<Json>,
}

impl Tiles {
    /// The picture `name`, whose file is to be `at` (without its ending).
    pub fn add(&mut self, name: String, at: String, png: &[u8], files: &mut Vec<(String, Vec<u8>)>) {
        let m = of(png);
        if let Some(m) = &m {
            let mut how = json!({ "flipbook_texture": at, "atlas_tile": name, "ticks_per_frame": m.ticks, "blend_frames": m.blend });
            if !m.order.is_empty() {
                how["frames"] = json!(m.order);
            }
            self.moving.push(how);
        }
        files.push((format!("{at}.png"), m.map_or(png, |m| m.column).to_vec()));
        self.named.insert(name, json!({ "textures": at }));
    }

    /// The files with both lists.
    pub fn write(self, files: &mut Vec<(String, Vec<u8>)>) {
        let all = json!({ "resource_pack_name": "vanilla", "texture_name": "atlas.terrain", "padding": 8, "num_mip_levels": 4, "texture_data": self.named });
        files.push(("textures/terrain_texture.json".into(), all.to_string().into_bytes()));
        if !self.moving.is_empty() {
            files.push(("textures/flipbook_textures.json".into(), Json::from(self.moving).to_string().into_bytes()));
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::plugin::{CustomBlock, CustomModel};

    /// Pictures of one colour each, one below the other.
    pub fn column(side: u32, colors: &[[u8; 4]]) -> Vec<u8> {
        let rgba = colors.iter().flat_map(|c| c.repeat((side * side) as usize)).collect();
        Image { w: side, h: side * colors.len() as u32, rgba }.encode_png()
    }

    pub fn content(blocks: Vec<CustomBlock>, models: Vec<CustomModel>) -> Content {
        Content {
            items: Vec::new(),
            blocks,
            icons: Vec::new(),
            menu_pictures: Vec::new(),
            item_boards: Vec::new(),
            recipes: Vec::new(),
            loot: Vec::new(),
            models,
            pictures: false,
            land: Vec::new(),
            world_files: Vec::new(),
            sounds: Vec::new(),
            mobs: Vec::new(),
            mob_changes: Vec::new(),
            picture_changes: Vec::new(),
            pack_files: Vec::new(),
            look: Vec::new(),
            player_animations: Vec::new(),
            own_body: false,
            skins: Vec::new(),
            songs: Vec::new(),
            horns: Vec::new(),
            paintings: Vec::new(),
            particles: Vec::new(),
            enchantments: Vec::new(),
            languages: Vec::new(),
            leaves_in_wind: None,
            plants_in_wind: None,
            glowing_pictures: Vec::new(),
        }
    }

    #[test]
    fn a_column_travels_in_its_first_picture() {
        let red = [200, 0, 0, 255];
        let green = [0, 200, 0, 255];
        let png = column(8, &[red, green]);
        let how = |order: &[u16]| PictureMoves { ticks: 300, blend: true, order: order.to_vec() };
        let made = with_column(&png, &how(&[1, 0, 0])).unwrap().unwrap();
        let first = Image::decode_png(&made).expect("still a picture");
        assert_eq!((first.w, first.h, first.get(7, 7)), (8, 8, green), "the first one that is shown");
        let m = of(&made).unwrap();
        assert_eq!((m.ticks, m.blend, m.steps(), m.column), (300, true, vec![1, 0, 0], png.as_slice()));
        assert_eq!(m.pictures().iter().map(|p| (p.w, p.h, p.get(0, 0))).collect::<Vec<_>>(), [(8, 8, red), (8, 8, green)]);
        assert_eq!(*still(&made), first.encode_png());
        assert_eq!(of(&with_column(&png, &how(&[])).unwrap().unwrap()).unwrap().steps(), [0, 1]);

        // What is no column stays as it is, and one that cannot be used says why.
        let plain = column(8, &[red]);
        assert!(with_column(&plain, &how(&[])).is_none() && of(&plain).is_none() && *still(&plain) == *plain);
        let why = |png: &[u8], order: &[u16]| with_column(png, &how(order)).unwrap().unwrap_err();
        assert!(why(&png, &[0, 2]).contains("names number 2"));
        assert!(why(&Image::new(16, 40).encode_png(), &[]).contains("column of square pictures"));
        assert!(why(&column(8, &[red; 65]), &[]).contains("at most 64 pictures"));
        assert!(why(&Image::new(256, 256 * 17).encode_png(), &[]).contains("4096 pixels"));
        assert!(with_column(&png[..40], &how(&[])).unwrap().is_err());
        assert!((0..made.len()).all(|n| of(&made[..n]).is_none_or(|_| n >= HEAD + 13)), "cut short");
        let said = |ticks| problem(Some(&PictureMoves { ticks, ..how(&[]) }));
        assert!(said(0).is_some() && said(1201).is_some() && said(1).is_none() && said(1200).is_none());
    }
}
