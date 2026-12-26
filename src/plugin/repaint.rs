//! Other pictures for the game's own blocks, items and mobs, for players of both editions. Each edition's resource packs
//! have names of their own for the same pictures, and some of them lie otherwise in the file: `same_pictures.txt` says
//! which is which (made by tools/picture_names), and here the one becomes the other.

use super::addons::{game_file, image};
use super::moving::{self, MAX_HEIGHT};
use super::{PackEdition, PackFile, PictureChange, PictureMoves};
use crate::skin::image::Image;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

const SAME: &str = include_str!("same_pictures.txt");
/// The largest side a block's or an item's picture keeps: more makes a phone's game slow.
const LARGEST: u32 = 1024;
/// The files that say which pictures of Bedrock's blocks move, and which picture is which.
pub const FLIPBOOKS: &str = "textures/flipbook_textures.json";
const TILES: &str = "textures/terrain_texture.json";

/// How a picture of Bedrock's becomes Java's.
#[derive(Clone, Copy, PartialEq, Debug)]
enum How {
    Same,
    /// Each pixel that is there at all fully: on Bedrock they say how much it glows.
    Solid,
    /// Each pixel fully.
    Opaque,
    /// Those that are dyed, and the others.
    Dyed,
    Undyed,
    /// See-through, which Bedrock says elsewhere.
    Water,
    /// Twice as high, with nothing below.
    Pad,
    Upper,
    Lower,
    Turn,
    /// Each side of its boxes turned by half, and the top where the bottom was.
    Chest,
    /// The same of a double one's left or right half.
    ChestLeft,
    ChestRight,
}

/// A picture that both editions have, by its name in each (without `textures/` and an ending).
struct Twin {
    java: &'static str,
    bedrock: String,
    /// Bedrock's own is a TGA file. The game may look for that ending first.
    targa: bool,
    how: How,
}

/// Bedrock's name for one that is called `java` there, as most are.
fn usual(java: &str) -> String {
    match java.split_once('/') {
        Some(("block", rest)) => format!("blocks/{rest}"),
        Some(("item", rest)) => format!("items/{rest}"),
        _ => java.to_string(),
    }
}

/// What the table says, by the names. (Only made where something asks for it.)
struct Table {
    twins: Vec<Twin>,
    java: HashMap<&'static str, usize>,
    bedrock: HashMap<String, Vec<usize>>,
    /// Those that only the one has, and only the other.
    only_java: HashSet<&'static str>,
    only_bedrock: HashSet<&'static str>,
}

fn table() -> &'static Table {
    static TABLE: LazyLock<Table> = LazyLock::new(|| {
        let twins: Vec<Twin> = twins().collect();
        let java = twins.iter().enumerate().map(|(i, t)| (t.java, i)).collect();
        let mut bedrock: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, twin) in twins.iter().enumerate() {
            bedrock.entry(twin.bedrock.clone()).or_default().push(i);
        }
        let only_bedrock = SAME.lines().filter_map(|l| l.strip_prefix("- ").map(|name| name.strip_suffix(".tga").unwrap_or(name))).collect();
        Table { java, bedrock, only_java: SAME.lines().filter_map(|l| l.strip_suffix(" -")).collect(), only_bedrock, twins }
    });
    &TABLE
}

fn twins() -> impl Iterator<Item = Twin> {
    SAME.lines().filter(|l| !l.starts_with('-') && !l.ends_with(" -")).map(|line| {
        let mut words = line.split(' ');
        let java = words.next().unwrap_or_default();
        let mut twin = Twin { java, bedrock: String::new(), targa: false, how: How::Same };
        for word in words {
            twin.how = match word {
                "solid" => How::Solid,
                "opaque" => How::Opaque,
                "dyed" => How::Dyed,
                "undyed" => How::Undyed,
                "water" => How::Water,
                "pad" => How::Pad,
                "upper" => How::Upper,
                "lower" => How::Lower,
                "turn" => How::Turn,
                "chest" => How::Chest,
                "chest-left" => How::ChestLeft,
                "chest-right" => How::ChestRight,
                "~" => continue,
                name => {
                    let plain = name.strip_suffix(".tga");
                    twin.targa = plain.is_some();
                    twin.bedrock = plain.unwrap_or(name).to_string();
                    continue;
                }
            };
        }
        if twin.bedrock.is_empty() {
            twin.bedrock = usual(java);
        }
        twin
    })
}

/// Whether Bedrock's game has a picture of this name (`blocks/stone`).
pub fn bedrock_has(name: &str) -> bool {
    table().bedrock.contains_key(name) || table().only_bedrock.contains(name)
}

/// Whether Java's game has a picture of this name, though Bedrock has none like it.
fn only_java(name: &str) -> bool {
    table().only_java.contains(name)
}

/// The picture of a chest as the other edition has it. Both halves of a double one are one box on Bedrock, twice as
/// wide, and on Java two pictures: `half` is the one this is, 0 the left and 1 the right.
fn chest(of: &Image, half: Option<u32>) -> Image {
    let n = of.h / 64;
    if n == 0 || of.h != n * 64 || of.w != of.h * if half.is_some() { 2 } else { 1 } {
        return of.clone();
    }
    let mut out = Image::new(64 * n, 64 * n);
    let wide = if half.is_some() { 15 } else { 14 };
    // Lid, body and lock: where each lies, and how wide, high and deep it is.
    for [u, v, w, h, d] in [[0, 0, wide, 5, 14], [0, 19, wide, 10, 14], [0, 0, if half.is_some() { 1 } else { 2 }, 4, 1]] {
        let big = if half.is_some() { 2 * w } else { w };
        // How far in the other box's side this one's begins.
        let (near, far) = match half {
            None => (0, 0),
            Some(0) => (w, 0),
            Some(_) => (0, w),
        };
        let (up, down) = ([u + d, v], [u + d + big, v]);
        let (north, south) = ([u + d, v + d], [u + d + big + d, v + d]);
        let sides = [
            ([u + d, v, w, d], down, near, false),
            ([u + d + w, v, w, d], up, near, false),
            ([u + d, v + d, w, h], south, far, true),
            ([u + d + w + d, v + d, w, h], north, near, true),
            ([u, v + d, d, h], [u, v + d], 0, true),
            ([u + d + w, v + d, d, h], [u + d + big, v + d], 0, true),
        ];
        // (Where the halves meet neither has a side.)
        let hidden = match half {
            None => 6,
            Some(0) => 4,
            Some(_) => 5,
        };
        for (_, (to, [x2, y2], more, turned)) in sides.into_iter().enumerate().filter(|(i, _)| *i != hidden) {
            let [x, y, w, h] = to.map(|k| k * n);
            let (x2, y2) = ((x2 + more) * n, y2 * n);
            for (i, j) in (0..h).flat_map(|j| (0..w).map(move |i| (i, j))) {
                let i2 = if turned { w - 1 - i } else { i };
                out.set(x + i, y + j, of.get(x2 + i2, y2 + h - 1 - j));
            }
        }
    }
    out
}

fn rows(of: &Image, from: u32, h: u32) -> Image {
    let at = |y: u32| (y * of.w * 4) as usize;
    Image { w: of.w, h, rgba: of.rgba[at(from)..at(from + h)].to_vec() }
}

fn turned(mut of: Image) -> Image {
    let all: Vec<u8> = of.rgba.chunks_exact(4).rev().flatten().copied().collect();
    of.rgba = all;
    of
}

fn with_alpha(mut of: Image, alpha: impl Fn(u8) -> u8) -> Image {
    of.rgba.iter_mut().skip(3).step_by(4).for_each(|a| *a = alpha(*a));
    of
}

impl How {
    fn java(self, of: Image) -> Image {
        match self {
            How::Same => of,
            How::Solid => with_alpha(of, |a| if a > 0 { 255 } else { 0 }),
            How::Opaque => with_alpha(of, |_| 255),
            How::Dyed => with_alpha(of, |a| if a == 255 { 255 } else { 0 }),
            How::Undyed => with_alpha(of, |a| if a > 0 && a < 255 { 255 } else { 0 }),
            How::Water => with_alpha(of, |a| a.min(180)),
            // (Unless the pack's has all of it already.)
            How::Pad if of.w == 2 * of.h => {
                let mut out = Image { w: of.w, h: 2 * of.h, rgba: of.rgba };
                out.rgba.resize((out.w * out.h * 4) as usize, 0);
                out
            }
            How::Upper | How::Lower if of.h > 1 => rows(&of, if self == How::Lower { of.h - of.h / 2 } else { 0 }, of.h / 2),
            How::Pad | How::Upper | How::Lower => of,
            How::Turn => turned(of),
            How::Chest => chest(&of, None),
            How::ChestLeft => chest(&of, Some(0)),
            How::ChestRight => chest(&of, Some(1)),
        }
    }

    /// The way back, where there is one.
    fn bedrock(self, of: Image) -> Option<Image> {
        match self {
            How::Same | How::Solid | How::Water => Some(of),
            How::Pad if of.w == of.h && of.h > 1 => Some(rows(&of, 0, of.h / 2)),
            How::Pad => Some(of),
            How::Turn => Some(turned(of)),
            How::Chest => Some(chest(&of, None)),
            How::Opaque | How::Dyed | How::Undyed | How::Upper | How::Lower | How::ChestLeft | How::ChestRight => None,
        }
    }
}

/// How many pictures lie below one another in it: those of blocks and items are squares.
fn strip(of: &Image) -> u32 {
    if of.h > of.w && of.h.is_multiple_of(of.w) { of.h / of.w } else { 1 }
}

/// With sides Java's atlas of blocks takes without making all others in it coarser: 16, 32, 64...
fn fitting(of: Image) -> Image {
    let n = strip(&of);
    let side = of.w.max(of.h / n).next_power_of_two().clamp(16, LARGEST);
    if (of.w, of.h) == (side, side * n) || side * n > MAX_HEIGHT.max(LARGEST) { of } else { of.scaled(side, side * n) }
}

/// Java's word on how a picture moves.
fn mcmeta(moves: &PictureMoves) -> Vec<u8> {
    let mut animation = json!({ "frametime": moves.ticks.max(1), "interpolate": moves.blend });
    if !moves.order.is_empty() {
        animation["frames"] = json!(moves.order);
    }
    json!({ "animation": animation }).to_string().into_bytes()
}

/// A page of Bedrock's letters (`font/glyph_e1`: 256 from U+E100 on, 16 to a row) for Java's game, those that something is
/// drawn for. Only pages of signs that no language has.
fn letters(page: &str, file: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let Some(first) = u32::from_str_radix(page, 16).ok().filter(|p| (0xe0..=0xf8).contains(p)) else { return Ok(Vec::new()) };
    let was = image(file)?;
    if was.w != was.h || was.w < 16 {
        return Err(format!("it is {}x{} pixels large, and a page of letters is a square", was.w, was.h));
    }
    // (The game takes none that are larger, each.)
    let side = was.w.next_multiple_of(16).min(16 * 256);
    let page_of = if side == was.w { was } else { was.scaled(side, side) };
    let cell = side / 16;
    let there = |column: u32, row: u32| (0..cell * cell).any(|i| page_of.get(column * cell + i % cell, row * cell + i / cell)[3] > 0);
    let letter = |column: u32, row: u32| char::from_u32(first << 8 | row << 4 | column).filter(|_| there(column, row)).unwrap_or('\0');
    let rows: Vec<String> = (0..16).map(|row| (0..16).map(|column| letter(column, row)).collect()).collect();
    if rows.iter().all(|row| row.chars().all(|c| c == '\0')) {
        return Ok(Vec::new());
    }
    let name = format!("font/glyph_{page}.png");
    // As tall as a line, as Bedrock's are.
    let font = json!({ "providers": [{ "type": "bitmap", "file": format!("minecraft:{name}"), "ascent": 8, "height": 9, "chars": rows }] });
    let mut out = vec![(format!("minecraft/textures/{name}"), page_of.encode_png())];
    out.extend(["default", "uniform"].map(|font_of| (format!("minecraft/font/{font_of}.json"), font.to_string().into_bytes())));
    Ok(out)
}

/// A picture of an add-on that stands in the place of Bedrock's own `name` (`blocks/stone`, `font/glyph_e1`), as files of a
/// pack for Java's game. None, if Java has nothing like it. `moves` is said of what lies below one another in it.
pub fn java_files(name: &str, file: &[u8], moves: &PictureMoves) -> Result<Vec<(String, Vec<u8>)>, String> {
    if let Some(page) = name.strip_prefix("font/glyph_") {
        return letters(page, file);
    }
    let mut read: Option<Image> = None;
    let mut out = Vec::new();
    for twin in table().bedrock.get(name).into_iter().flatten().map(|i| &table().twins[*i]) {
        let was = match &read {
            Some(image) => image,
            None => read.insert(image(file)?),
        };
        let atlas = twin.java.starts_with("block/") || twin.java.starts_with("item/");
        let made = twin.how.java(was.clone());
        let made = if atlas { fitting(made) } else { made };
        let moving = atlas && strip(&made) > 1;
        // (As it is, if there is nothing to change about it.)
        let bytes = if made == *was && file.starts_with(b"\x89PNG") { file.to_vec() } else { made.encode_png() };
        let path = format!("minecraft/textures/{}.png", twin.java);
        if moving {
            out.push((format!("{path}.mcmeta"), mcmeta(moves)));
        }
        out.push((path, bytes));
    }
    Ok(out)
}

/// The files of the packs for both editions that show another picture in place of one of the game's own. And what is to
/// be said about it.
pub fn files(change: &PictureChange) -> Result<(Vec<PackFile>, Option<String>), String> {
    let name = change.picture.strip_prefix("minecraft:").unwrap_or(&change.picture);
    let fine = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "_/".contains(c);
    if !name.contains('/') || !name.chars().all(fine) || name.split('/').any(str::is_empty) {
        return Err("that is not how the game's pictures are called (`block/stone`, `item/apple`)".into());
    }
    if let Some(why) = moving::problem(change.moves.as_ref()) {
        return Err(why);
    }
    let image = Image::decode_png_within(&change.texture, MAX_HEIGHT)?;
    let atlas = name.starts_with("block/") || name.starts_with("item/");
    if atlas {
        let n = strip(&image);
        if image.w * n != image.h {
            return Err(format!("it is {}x{} pixels large, and pictures of blocks and items are squares", image.w, image.h));
        }
        if n > 1 && change.moves.is_none() {
            return Err(format!("{n} pictures lie below one another in it, and nothing says how they move"));
        }
    }
    let twin = table().java.get(name).map(|i| &table().twins[*i]);
    if twin.is_none() && !only_java(name) {
        return Err("the game has no picture of that name".into());
    }
    let file = |edition: PackEdition, path: String, contents: Vec<u8>| PackFile { edition, path, contents };
    let mut out = vec![file(PackEdition::Java, format!("minecraft/textures/{name}.png"), change.texture.clone())];
    let moves = change.moves.as_ref().filter(|_| atlas && strip(&image) > 1);
    if let Some(moves) = moves {
        out.push(file(PackEdition::Java, format!("minecraft/textures/{name}.png.mcmeta"), mcmeta(moves)));
    }
    let only = |why: &str| Some(format!("{why}: only Java players see the new one"));
    let Some(twin) = twin else { return Ok((out, only("Bedrock's game has no picture like it"))) };
    let mut image = image;
    let block = twin.bedrock.starts_with("blocks/");
    if !block && strip(&image) > 1 && atlas {
        // (Nothing moves in the hand of a Bedrock player.)
        image = rows(&image, 0, image.w);
    }
    let Some(mut image) = twin.how.bedrock(image) else { return Ok((out, only("Bedrock's game has it together with others in one picture"))) };
    let path = format!("textures/{}", twin.bedrock);
    if let Some(moves) = moves.filter(|_| block) {
        let books: Vec<Value> = tiles(&path).into_iter().map(|tile| flipbook(&path, &tile, moves)).collect();
        match books.is_empty() {
            // (Mojang could not be asked what the game calls it: until then it stands still.)
            true => image = rows(&image, 0, image.w),
            false => out.push(file(PackEdition::Bedrock, FLIPBOOKS.into(), Value::Array(books).to_string().into_bytes())),
        }
    }
    out.push(match twin.targa {
        true => file(PackEdition::Bedrock, format!("{path}.tga"), targa(&image)),
        false => file(PackEdition::Bedrock, format!("{path}.png"), image.encode_png()),
    });
    Ok((out, None))
}

/// The files that plugins bring for the packs, with those of the pictures they change.
pub fn and_files(changes: Vec<(String, PictureChange)>, mut files: Vec<(String, PackFile)>) -> Vec<(String, PackFile)> {
    for (plugin, change) in changes {
        match self::files(&change) {
            Ok((made, said)) => {
                if let Some(said) = said {
                    log::info!("plugin {plugin}: another picture for {}: {said}", change.picture);
                }
                files.extend(made.into_iter().map(|f| (plugin.clone(), f)));
            }
            Err(why) => log::error!("plugin {plugin}: another picture for {} is left out: {why}", change.picture),
        }
    }
    files
}

fn flipbook(path: &str, tile: &str, moves: &PictureMoves) -> Value {
    let mut book = json!({ "flipbook_texture": path, "atlas_tile": tile, "ticks_per_frame": moves.ticks.max(1), "blend_frames": moves.blend });
    if !moves.order.is_empty() {
        book["frames"] = json!(moves.order);
    }
    book
}

/// The names that Bedrock's atlas of blocks has for a picture (`textures/blocks/stone`).
fn tiles(path: &str) -> Vec<String> {
    let Some(known) = game_file(TILES) else { return Vec::new() };
    tiles_in(&serde_json::from_str(&crate::vanilla::bedrock::without_comments(&String::from_utf8_lossy(&known))).unwrap_or_default(), path)
}

fn tiles_in(known: &Value, path: &str) -> Vec<String> {
    let mut found: Vec<String> =
        known["texture_data"].as_object().into_iter().flatten().filter(|(_, v)| v["textures"] == path).map(|(k, _)| k.clone()).collect();
    found.sort();
    found
}

/// The picture as a TGA file, as Bedrock's own are.
fn targa(of: &Image) -> Vec<u8> {
    let (w, h) = ((of.w as u16).to_le_bytes(), (of.h as u16).to_le_bytes());
    // Colours as they are, 32 bits a pixel, the first line at the top.
    let mut out = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, w[0], w[1], h[0], h[1], 32, 0x28];
    out.extend(of.rgba.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture with another colour at every place.
    fn spotted(w: u32, h: u32) -> Image {
        let rgba = (0..w * h).flat_map(|i| [(i % 251) as u8, (i / 251) as u8, 7, 255]).collect();
        Image { w, h, rgba }
    }

    fn change(picture: &str, image: &Image, moves: Option<PictureMoves>) -> PictureChange {
        PictureChange { picture: picture.into(), texture: image.encode_png(), moves }
    }

    fn paths(of: &[PackFile]) -> Vec<&str> {
        of.iter().map(|f| f.path.as_str()).collect()
    }

    #[test]
    fn the_table_of_pictures_can_be_read() {
        let all = &table().twins;
        assert!(all.len() > 2000, "{}", all.len());
        let fine = |name: &str| name.contains('/') && !name.contains("//") && !name.contains(' ') && !name.starts_with('/') && !name.ends_with('/');
        for twin in all {
            assert!(fine(twin.java) && fine(&twin.bedrock), "{} {}", twin.java, twin.bedrock);
            assert!(twin.java.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_/".contains(c)), "{}", twin.java);
        }
        let mut names: Vec<&str> = all.iter().map(|t| t.java).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all.len(), "one stands there twice");
        let of = |java: &str| all.iter().find(|t| t.java == java).map(|t| (t.bedrock.clone(), t.targa, t.how));
        assert_eq!(of("block/stone"), Some(("blocks/stone".into(), false, How::Same)));
        assert_eq!(of("block/oak_leaves").map(|t| t.0), Some("blocks/leaves_oak".into()));
        assert_eq!(of("block/grass_block_side"), Some(("blocks/grass_side".into(), true, How::Opaque)));
        assert_eq!(of("entity/chest/normal_left"), Some(("entity/chest/double_normal".into(), false, How::ChestLeft)));
        assert!(bedrock_has("blocks/planks_oak") && !bedrock_has("blocks/oak_planks"));
        assert!(!only_java("block/stone") && !only_java("block/nothing"));
    }

    #[test]
    fn both_editions_get_the_picture_under_their_own_names() {
        let image = spotted(32, 32);
        let (made, said) = files(&change("minecraft:block/oak_planks", &image, None)).unwrap();
        assert_eq!(paths(&made), ["minecraft/textures/block/oak_planks.png", "textures/blocks/planks_oak.png"]);
        assert!(made[0].edition == PackEdition::Java && made[1].edition == PackEdition::Bedrock && said.is_none());
        assert!(made.iter().all(|f| super::image(&f.contents).unwrap() == image));
        // One that is a TGA file on Bedrock is one again.
        let (made, _) = files(&change("block/oak_leaves", &image, None)).unwrap();
        assert_eq!(made[1].path, "textures/blocks/leaves_oak.tga");
        assert!(super::image(&made[1].contents).unwrap() == image);
        // On Bedrock it is one picture with its overlay.
        let (made, said) = files(&change("block/grass_block_side", &image, None)).unwrap();
        assert!(made.len() == 1 && said.is_some_and(|s| s.contains("only Java players")));
    }

    #[test]
    fn a_picture_with_something_wrong_is_left_out_and_it_is_said_why() {
        let square = spotted(16, 16);
        let column = spotted(16, 48);
        let why = |picture: &str, image: &Image| files(&change(picture, image, None)).err().unwrap_or_default();
        assert!(why("stone", &square).contains("not how the game's pictures are called"));
        assert!(why("block/Stone.png", &square).contains("not how the game's pictures are called"));
        assert!(why("block/../stone", &square).contains("not how the game's pictures are called"));
        assert!(why("block/no_such_stone", &square).contains("no picture of that name"));
        assert!(why("block/stone", &spotted(16, 20)).contains("squares"));
        assert!(why("block/stone", &column).contains("3 pictures"));
        assert!(files(&PictureChange { picture: "block/stone".into(), texture: b"GIF89a".to_vec(), moves: None }).is_err());
        assert_eq!(why("entity/pig/pig_temperate", &spotted(64, 64)), "");
    }

    #[test]
    fn pictures_that_move_move_on_java_and_those_of_blocks_on_bedrock() {
        let moves = PictureMoves { ticks: 3, blend: true, order: vec![0, 2, 1] };
        let column = spotted(16, 48);
        let (made, _) = files(&change("item/apple", &column, Some(moves.clone()))).unwrap();
        assert_eq!(paths(&made), ["minecraft/textures/item/apple.png", "minecraft/textures/item/apple.png.mcmeta", "textures/items/apple.png"]);
        let meta: Value = serde_json::from_slice(&made[1].contents).unwrap();
        assert_eq!(meta, json!({ "animation": { "frametime": 3, "interpolate": true, "frames": [0, 2, 1] } }));
        assert_eq!(super::image(&made[2].contents).unwrap(), rows(&column, 0, 16));
        // Bedrock's list of those that move goes by the names in its atlas.
        let known = json!({ "texture_data": {
            "one": { "textures": "textures/blocks/stone" }, "two": { "textures": ["textures/blocks/stone"] }, "a": { "textures": "textures/blocks/stone" },
        } });
        assert_eq!(tiles_in(&known, "textures/blocks/stone"), ["a", "one"]);
        assert_eq!(
            flipbook("textures/blocks/stone", "a", &moves),
            json!({ "flipbook_texture": "textures/blocks/stone", "atlas_tile": "a", "ticks_per_frame": 3, "blend_frames": true, "frames": [0, 2, 1] })
        );
    }

    #[test]
    fn an_add_ons_picture_becomes_all_that_java_makes_of_it() {
        let still = PictureMoves { ticks: 1, blend: false, order: Vec::new() };
        let mut side = spotted(16, 16);
        // (The lower part is no grass: it is not dyed.)
        for i in 128..256 {
            side.rgba[i * 4 + 3] = 0;
        }
        let made = java_files("blocks/grass_side", &targa(&side), &still).unwrap();
        let of = |name: &str| made.iter().find(|(p, _)| p == &format!("minecraft/textures/block/{name}.png")).map(|(_, b)| super::image(b).unwrap());
        assert!(of("grass_block_side_overlay").unwrap() == side);
        assert!(of("grass_block_side").unwrap().rgba.iter().skip(3).step_by(4).all(|a| *a == 255));
        // One that is not made for Java's atlas is drawn larger, and one that moves gets a word on how.
        let made = java_files("blocks/stone", &spotted(24, 48).encode_png(), &still).unwrap();
        assert_eq!(
            made.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(),
            ["minecraft/textures/block/stone.png.mcmeta", "minecraft/textures/block/stone.png"]
        );
        assert_eq!((super::image(&made[1].1).unwrap().w, super::image(&made[1].1).unwrap().h), (32, 64));
        assert!(java_files("blocks/no_such_stone", b"whatever it is", &still).unwrap().is_empty());
        assert!(java_files("blocks/stone", b"whatever it is", &still).is_err());
    }

    #[test]
    fn a_page_of_letters_gets_a_font_on_java() {
        let still = PictureMoves { ticks: 1, blend: false, order: Vec::new() };
        let mut page = Image::new(128, 128);
        page.set(9, 1, [255, 0, 0, 255]);
        page.set(127, 127, [255, 0, 0, 255]);
        let made = java_files("font/glyph_e1", &page.encode_png(), &still).unwrap();
        assert_eq!(
            made.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(),
            ["minecraft/textures/font/glyph_e1.png", "minecraft/font/default.json", "minecraft/font/uniform.json"]
        );
        let font: Value = serde_json::from_slice(&made[1].1).unwrap();
        let rows: Vec<&str> = font["providers"][0]["chars"].as_array().unwrap().iter().map(|r| r.as_str().unwrap()).collect();
        assert!(rows.len() == 16 && rows.iter().all(|r| r.chars().count() == 16));
        assert!(rows[0].starts_with("\0\u{e101}\0") && rows[15].ends_with("\0\u{e1ff}") && rows[1].chars().all(|c| c == '\0'));
        assert!(java_files("font/glyph_00", &page.encode_png(), &still).unwrap().is_empty());
        assert!(java_files("font/glyph_e1", &Image::new(64, 64).encode_png(), &still).unwrap().is_empty());
    }

    #[test]
    fn chests_lie_otherwise_in_the_picture() {
        // Turned back it is what it was, where the game looks.
        let all = spotted(64, 64);
        let there = chest(&all, None);
        assert!(there != all);
        let again = chest(&there, None);
        assert!((0..14).all(|x| (14..19).all(|y| again.get(x, y) == all.get(x, y))));
        // The front of a double one's body: its left half is the left picture's, as seen from the front.
        let mut double = Image::new(128, 64);
        for (x, y) in (0..30).flat_map(|x| (0..10).map(move |y| (x, y))) {
            double.set(14 + x, 33 + y, if x < 15 { [255, 0, 0, 255] } else { [0, 0, 255, 255] });
        }
        let (left, right) = (chest(&double, Some(0)), chest(&double, Some(1)));
        assert_eq!((left.w, left.h, right.w, right.h), (64, 64, 64, 64));
        let colours = |of: &Image| {
            let mut seen: Vec<[u8; 4]> = of.rgba.chunks_exact(4).filter(|p| p[3] > 0).map(|p| [p[0], p[1], p[2], p[3]]).collect();
            seen.sort_unstable();
            seen.dedup();
            seen
        };
        assert!(colours(&left).len() == 1 && colours(&right).len() == 1 && colours(&left) != colours(&right));
        // Whatever its size, nothing is looked for outside of it.
        for (w, h) in [(1, 1), (64, 32), (128, 128), (100, 64), (3, 200), (64, 63)] {
            for how in [How::Chest, How::ChestLeft, How::ChestRight, How::Pad, How::Upper, How::Lower, How::Turn, How::Water] {
                let of = how.java(spotted(w, h));
                assert_eq!(of.rgba.len(), (of.w * of.h * 4) as usize);
                how.bedrock(spotted(w, h));
            }
        }
    }
}
