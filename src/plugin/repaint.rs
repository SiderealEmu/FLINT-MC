//! Other pictures for the game's own blocks, items and mobs, for players of both editions. Each edition's resource packs
//! have names of their own for the same pictures, and some of them lie otherwise in the file: `same_pictures.txt` says
//! which is which (made by tools/picture_names), and here the one becomes the other.

use super::addons::{game_file, image};
use super::moving::{self, MAX_HEIGHT};
use super::{PackEdition, PackFile, PictureChange, PictureMoves};
use crate::skin::image::Image;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};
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
    /// Twice as wide, with nothing on the right.
    Wide,
    /// There is more on it on Bedrock, at places where Java's has nothing: what is worn over it.
    Over,
    Turn,
    /// Each side of its boxes turned by half, and the top where the bottom was.
    Chest,
    /// The same of a double one's left or right half.
    ChestLeft,
    ChestRight,
    /// One of many on a sheet of 16 by 16 blocks: where it lies there, and how large it is.
    At([u8; 4]),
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
                "wide" => How::Wide,
                "over" => How::Over,
                "turn" => How::Turn,
                "chest" => How::Chest,
                "chest-left" => How::ChestLeft,
                "chest-right" => How::ChestRight,
                "~" => continue,
                at if at.starts_with("at:") => {
                    let mut numbers = at[3..].split(',').filter_map(|n| n.parse().ok());
                    How::At(std::array::from_fn(|_| numbers.next().unwrap_or(1)))
                }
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

/// The picture of Bedrock's that is the same as this one of Java's (`block/poppy`: `blocks/flower_rose`).
pub fn on_bedrock(java: &str) -> Option<&'static str> {
    let table = table();
    Some(table.twins[*table.java.get(java)?].bedrock.as_str())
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
    chest_pixels(n, half, |[x, y], [x2, y2]| out.set(x, y, of.get(x2, y2)));
    out
}

/// Bedrock's picture of a double chest, of Java's two.
fn double_chest(left: &Image, right: &Image) -> Option<Image> {
    let n = left.h / 64;
    if n == 0 || [left, right].iter().any(|i| (i.w, i.h) != (n * 64, n * 64)) {
        return None;
    }
    let mut out = Image::new(128 * n, 64 * n);
    for (half, of) in [left, right].into_iter().enumerate() {
        chest_pixels(n, Some(half as u32), |[x, y], [x2, y2]| out.set(x2, y2, of.get(x, y)));
    }
    Some(out)
}

/// Where each pixel of a chest's picture lies in the one edition's and in the other's (of a half of a double one: in
/// Java's, and in Bedrock's).
fn chest_pixels(n: u32, half: Option<u32>, mut each: impl FnMut([u32; 2], [u32; 2])) {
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
                each([x + i, y + j], [x2 + i2, y2 + h - 1 - j]);
            }
        }
    }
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
            How::Solid | How::Over => with_alpha(of, |a| if a > 0 { 255 } else { 0 }),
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
            How::Wide if of.w == of.h => {
                let mut out = Image::new(2 * of.w, of.h);
                out.blit(&How::Solid.java(of.clone()), [0, 0, of.w, of.h], [0, 0, of.w, of.h], false);
                out
            }
            How::Upper | How::Lower if of.h > 1 => rows(&of, if self == How::Lower { of.h - of.h / 2 } else { 0 }, of.h / 2),
            How::Pad | How::Wide | How::Upper | How::Lower => of,
            How::Turn => turned(of),
            How::Chest => chest(&of, None),
            How::ChestLeft => chest(&of, Some(0)),
            How::ChestRight => chest(&of, Some(1)),
            How::At(at) => {
                let of = if of.w == of.h && of.w.is_multiple_of(16) { of } else { of.scaled(256, 256) };
                let [x, y, w, h] = at.map(|n| n as u32 * (of.w / 16));
                let mut out = Image::new(w, h);
                out.blit(&of, [x, y, w, h], [0, 0, w, h], false);
                out
            }
        }
    }

    /// The way back, where it is all of the picture.
    fn bedrock(self, of: Image) -> Image {
        match self {
            How::Pad if of.w == of.h && of.h > 1 => rows(&of, 0, of.h / 2),
            How::Wide if of.w == 2 * of.h => {
                let mut out = Image::new(of.h, of.h);
                out.blit(&of, [0, 0, of.h, of.h], [0, 0, of.h, of.h], false);
                out
            }
            How::Water => with_alpha(of, |a| (a as u32 * 4 / 3).min(255) as u8),
            How::Turn => turned(of),
            How::Chest => chest(&of, None),
            _ => of,
        }
    }

    /// Bedrock's has more in it than this one of Java's.
    fn is_part(self) -> bool {
        matches!(self, How::Opaque | How::Dyed | How::Undyed | How::Upper | How::Lower | How::ChestLeft | How::ChestRight | How::At(_))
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
    let was_wide = was.w;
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
    // Bedrock draws each pixel of a page as large as one of its letters, and the page's places stand on the line.
    let high = (was_wide / 16).clamp(1, 256);
    let font = json!({ "providers": [{ "type": "bitmap", "file": format!("minecraft:{name}"), "ascent": high - 1, "height": high, "chars": rows }] });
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
    files_among(change, &[])
}

/// The same, where these are changed too: Bedrock's may be one picture of several of them.
fn files_among(change: &PictureChange, all: &[(String, PictureChange)]) -> Result<(Vec<PackFile>, Option<String>), String> {
    fn called(c: &PictureChange) -> &str {
        c.picture.strip_prefix("minecraft:").unwrap_or(&c.picture)
    }
    let name = called(change);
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
    if twin.is_none() {
        return Ok((out, only("Bedrock's game has no picture like it")));
    }
    let picture = |java: &str| {
        if java == name {
            return Some((change.texture.clone(), moves.cloned()));
        }
        let (_, other) = all.iter().find(|(_, c)| called(c) == java)?;
        Image::decode_png_within(&other.texture, MAX_HEIGHT).is_ok().then(|| (other.texture.clone(), None))
    };
    let Bedrocks { files, books, notes } = bedrock_files(&[name], &picture);
    if !books.is_empty() {
        out.push(file(PackEdition::Bedrock, FLIPBOOKS.into(), Value::Array(books).to_string().into_bytes()));
    }
    out.extend(files.into_iter().map(|(path, contents)| file(PackEdition::Bedrock, path, contents)));
    Ok((out, notes.into_iter().next()))
}

/// What becomes of pictures for Java players in a pack for Bedrock's game: the files, how those of blocks move, and what
/// could not be done.
#[derive(Default)]
pub struct Bedrocks {
    pub files: Vec<(String, Vec<u8>)>,
    pub books: Vec<Value>,
    pub notes: Vec<String>,
}

/// A PNG by what Java calls the picture (`block/stone`), and how it moves.
type Pictures<'a> = dyn Fn(&str) -> Option<(Vec<u8>, Option<PictureMoves>)> + Sync + 'a;

/// Bedrock's pictures of these of Java's, as far as both have them.
pub fn bedrock_files(names: &[&str], picture: &Pictures) -> Bedrocks {
    let table = table();
    let theirs: BTreeSet<&str> = names.iter().filter_map(|n| table.java.get(n)).map(|i| table.twins[*i].bedrock.as_str()).collect();
    let theirs: Vec<&str> = theirs.into_iter().collect();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).min(theirs.len().div_ceil(16)).max(1);
    // (Large packs have thousands. Which core made one does not show.)
    let parts: Vec<Vec<Result<One, String>>> = std::thread::scope(|s| {
        let work = |part: Vec<&'static str>| s.spawn(move || part.into_iter().map(|name| bedrock_file(name, picture)).collect());
        let running: Vec<_> = (0..cores).map(|n| work(theirs.iter().skip(n).step_by(cores).copied().collect())).collect();
        running.into_iter().map(|t| t.join().unwrap_or_default()).collect()
    });
    let mut out = Bedrocks::default();
    let mut parts: Vec<_> = parts.into_iter().map(Vec::into_iter).collect();
    for n in 0..theirs.len() {
        match parts[n % cores].next() {
            Some(Ok(One { file, books })) => {
                out.files.push(file);
                out.books.extend(books);
            }
            Some(Err(why)) => out.notes.push(format!("textures/{} is not changed for Bedrock players: {why}", theirs[n])),
            None => {}
        }
    }
    out
}

struct One {
    file: (String, Vec<u8>),
    books: Vec<Value>,
}

/// Bedrock's picture of this name made of Java's.
fn bedrock_file(name: &'static str, picture: &Pictures) -> Result<One, String> {
    let table = table();
    let twins: Vec<&Twin> = table.bedrock[name].iter().map(|i| &table.twins[*i]).collect();
    let targa = twins.iter().any(|t| t.targa);
    let path = format!("textures/{name}");
    let own = || ["png", "tga"].iter().find_map(|ending| image(&game_file(&format!("{path}.{ending}"))?).ok());
    let block = name.starts_with("blocks/");
    let atlas = block || name.starts_with("items/");

    // Several of Java's, each of which is a part of it there.
    if twins.iter().any(|t| t.how.is_part()) {
        let read = |t: &&Twin| picture(t.java).map(|(png, _)| Image::decode_png_within(&png, MAX_HEIGHT)).transpose();
        let parts: Vec<(How, Option<Image>)> = twins.iter().map(|t| Ok((t.how, read(t)?))).collect::<Result<_, String>>()?;
        let made = together(parts, own)?;
        return Ok(One { file: written(&path, targa, &if atlas { fitting(made) } else { made }), books: Vec::new() });
    }

    // (Of several that are all as it is, the one that is called like it, or else the first.)
    let last = |name: &str| name.rsplit('/').next().map(str::to_string);
    let mut there: Vec<_> = twins.iter().filter_map(|t| Some((t, picture(t.java)?))).collect();
    there.sort_by_key(|(t, _)| last(t.java) != last(name));
    let (twin, (png, moves)) = there.into_iter().next().ok_or("it is not in the pack")?;
    let mut now = Image::decode_png_within(&png, MAX_HEIGHT)?;
    let mut books = Vec::new();
    if atlas {
        let n = strip(&now);
        if now.w * n != now.h {
            return Err(format!("it is {}x{} pixels large, and pictures of blocks and items are squares", now.w, now.h));
        }
        now = fitting(now);
        if n > 1 {
            // (Nothing moves in the hand of a Bedrock player. If Mojang could not be asked what the game calls it, it stands still.)
            books = moves.iter().filter(|_| block).flat_map(|m| tiles(&path).into_iter().map(|tile| flipbook(&path, &tile, m))).collect();
            if books.is_empty() {
                now = rows(&now, 0, now.w);
            }
        }
        if block && strip(&now) == 1 && moving_there(&path) {
            // The game goes on turning its pages, so there are as many as in its own, all alike.
            let pages = own().map_or(1, |own| strip(&own)).max(1);
            let side = now.w.min((MAX_HEIGHT / pages + 1).next_power_of_two() / 2).max(1);
            now = now.scaled(side, side);
            now = Image { w: side, h: side * pages, rgba: now.rgba.repeat(pages as usize) };
        }
    }
    let now = match twin.how {
        How::Solid | How::Wide => lit(twin.how.bedrock(now), own().as_ref(), 255),
        How::Over => match own().map(|own| own.scaled(now.w, now.h)) {
            Some(mut own) => {
                for (to, from) in own.rgba.chunks_exact_mut(4).zip(now.rgba.chunks_exact(4)).filter(|(_, from)| from[3] > 0) {
                    // (What it says there of what glows stays.)
                    to[..3].copy_from_slice(&from[..3]);
                    to[3] = if to[3] == 0 { 255 } else { to[3] };
                }
                own
            }
            None => now,
        },
        how => how.bedrock(now),
    };
    // (As it is, if there is nothing to change about it and the game reads such a file: neither gray nor interlaced.)
    let as_it_is = !targa && matches!(png.get(24..29), Some([8, 2 | 3 | 6, _, _, 0])) && Image::decode_png_within(&png, MAX_HEIGHT).is_ok_and(|was| was == now);
    Ok(One { file: if as_it_is { (format!("{path}.png"), png) } else { written(&path, targa, &now) }, books })
}

fn written(path: &str, targa: bool, image: &Image) -> (String, Vec<u8>) {
    if targa { (format!("{path}.tga"), self::targa(image)) } else { (format!("{path}.png"), image.encode_png()) }
}

/// The picture with what the game's own says in its alpha, which is not how clear it is but what glows or is dyed.
/// `usual`: where it says nothing.
fn lit(mut of: Image, own: Option<&Image>, usual: u8) -> Image {
    let own = own.map(|own| own.scaled(of.w, of.h));
    for i in (3..of.rgba.len()).step_by(4).filter(|i| of.rgba[*i] > 0).collect::<Vec<_>>() {
        of.rgba[i] = own.as_ref().map(|own| own.rgba[i]).filter(|a| *a > 0).unwrap_or(usual);
    }
    of
}

/// A sheet of Bedrock's with these of Java's on it, and the game's own for the rest.
fn sheet(parts: &[(How, Option<Image>)], own: Option<Image>) -> Result<Image, String> {
    let given: Vec<([u32; 4], &Image)> = parts
        .iter()
        .filter_map(|(how, part)| match how {
            How::At(at) => Some((at.map(u32::from), part.as_ref()?)),
            _ => None,
        })
        .collect();
    // (As fine as the finest of them.)
    let block = given.iter().map(|([_, _, w, h], p)| p.w.div_ceil((*w).max(1)).max(p.h.div_ceil((*h).max(1)))).max().ok_or("it is not in the pack")?;
    let block = block.next_power_of_two().clamp(16, LARGEST / 16);
    let mut out = own.ok_or("a part of it is not in the pack, and Mojang could not be asked for the game's own")?.scaled(16 * block, 16 * block);
    for (at, picture) in given {
        out.blit(picture, [0, 0, picture.w, picture.h], at.map(|n| n * block), false);
    }
    Ok(out)
}

/// What Bedrock's pictures say of a pixel that is there and is not dyed.
const UNDYED: u8 = 3;

/// Bedrock's picture that is made of several of Java's. Those that a pack does not have are as in the game's own.
fn together(mut parts: Vec<(How, Option<Image>)>, own: impl Fn() -> Option<Image>) -> Result<Image, String> {
    if parts.iter().any(|(how, _)| matches!(how, How::At(_))) {
        return sheet(&parts, own());
    }
    let has = |parts: &[(How, Option<Image>)], how: How| parts.iter().any(|(h, _)| *h == how);
    if has(&parts, How::Dyed) && !has(&parts, How::Undyed) && !has(&parts, How::Solid) {
        // (The rest of it has no picture in Java's game.)
        parts.push((How::Undyed, None));
    }
    let halves = has(&parts, How::Upper) || has(&parts, How::Lower);
    let own = if halves || parts.iter().any(|(_, p)| p.is_none()) { own() } else { None };
    let (w, h) = parts.iter().filter_map(|(_, p)| p.as_ref()).map(|p| (p.w, p.h)).max().ok_or("it is not in the pack")?;
    let mut given = Vec::new();
    for (how, part) in parts {
        let part = match part {
            Some(part) => part,
            None => how.java(own.clone().ok_or("a part of it is not in the pack, and Mojang could not be asked for the game's own")?),
        };
        given.push((how, if (part.w, part.h) == (w, h) { part } else { part.scaled(w, h) }));
    }
    let part = |how: How| given.iter().find(|(h, _)| *h == how).map(|(_, p)| p);
    if halves {
        let mut out = Image::new(w, 2 * h);
        for (how, y) in [(How::Upper, 0), (How::Lower, h)] {
            if let Some(half) = part(how) {
                out.blit(half, [0, 0, w, h], [0, y, w, h], false);
            }
        }
        return Ok(lit(out, own.as_ref(), 255));
    }
    if let (Some(left), Some(right)) = (part(How::ChestLeft), part(How::ChestRight)) {
        return double_chest(left, right).ok_or_else(|| format!("the halves of a chest are squares of 64 pixels or a multiple of that, not {w}x{h}"));
    }
    let mut out = Image::new(w, h);
    let mut draw = |of: Option<&Image>, alpha: u8| {
        for (to, from) in out.rgba.chunks_exact_mut(4).zip(of.into_iter().flat_map(|of| of.rgba.chunks_exact(4))).filter(|(_, from)| from[3] > 0) {
            to.copy_from_slice(&[from[0], from[1], from[2], alpha]);
        }
    };
    // Grass at the side of a block: what is dyed lies over the rest, which shows nothing of its own that is clear.
    draw(part(How::Opaque), 0);
    draw(part(How::Same), 255);
    draw(part(How::Solid), if part(How::Dyed).is_some() { UNDYED } else { 255 });
    draw(part(How::Dyed), 255);
    draw(part(How::Undyed), UNDYED);
    Ok(out)
}

/// A picture with one over it that is dyed, as Bedrock tells them apart: a tame animal and its collar.
pub fn with_dyed(under: Image, dyed: Option<Image>) -> Image {
    let whole = |of: Image| with_alpha(of, |a| if a > 0 { UNDYED } else { 0 });
    match dyed {
        Some(dyed) => together(vec![(How::Solid, Some(under.clone())), (How::Dyed, Some(dyed))], || None).unwrap_or_else(|_| whole(under)),
        None => whole(under),
    }
}

/// The files that plugins bring for the packs, with those of the pictures they change.
pub fn and_files(changes: Vec<(String, PictureChange)>, mut files: Vec<(String, PackFile)>) -> Vec<(String, PackFile)> {
    for (plugin, change) in &changes {
        match files_among(change, &changes) {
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

/// Whether the game's own at that place in the atlas moves (`textures/blocks/lava_still`).
fn moving_there(path: &str) -> bool {
    static MOVING: LazyLock<HashSet<String>> = LazyLock::new(|| {
        let known: Value = game_file(FLIPBOOKS)
            .and_then(|f| serde_json::from_str(&crate::vanilla::bedrock::without_comments(&String::from_utf8_lossy(&f))).ok())
            .unwrap_or_default();
        known.as_array().into_iter().flatten().filter_map(|book| book["flipbook_texture"].as_str().map(str::to_string)).collect()
    });
    MOVING.contains(path)
}

/// The names that Bedrock's atlas of blocks has for a picture (`textures/blocks/stone`).
fn tiles(path: &str) -> Vec<String> {
    static KNOWN: LazyLock<Value> = LazyLock::new(|| {
        let known = game_file(TILES).unwrap_or_default();
        serde_json::from_str(&crate::vanilla::bedrock::without_comments(&String::from_utf8_lossy(&known))).unwrap_or_default()
    });
    tiles_in(&KNOWN, path)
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
        assert_eq!(of("painting/skeleton"), Some(("painting/kz".into(), false, How::At([12, 4, 4, 3]))));
        assert!(only_java("painting/orb") && all.iter().all(|t| !matches!(t.how, How::At([x, y, w, h]) if w * h == 0 || x + w > 16 || y + h > 16)));
        assert!(bedrock_has("blocks/planks_oak") && !bedrock_has("blocks/oak_planks"));
        assert!(!only_java("block/stone") && !only_java("block/nothing"));
        assert_eq!([of("entity/sheep/sheep_baby"), of("entity/zombie/drowned")].map(|t| t.unwrap().2), [How::Wide, How::Over]);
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
        // (On Bedrock it is one picture with its overlay, which is the game's own then, if Mojang can be asked.)
        let (made, said) = files(&change("block/grass_block_side", &image, None)).unwrap();
        assert_eq!(made.len() == 1, said.is_some(), "{said:?}");
        let (made, said) = files(&change("block/amethyst_cluster_nowhere", &image, None)).err().map_or((1, None), |why| (0, Some(why)));
        assert!(made == 0 && said.is_some());
    }

    #[test]
    fn what_is_one_picture_on_bedrock_is_made_of_all_that_java_has() {
        let one = |colour: [u8; 4], at: std::ops::Range<u32>| {
            let mut out = Image::new(4, 4);
            at.for_each(|i| out.set(i % 4, i / 4, colour));
            out
        };
        let (red, blue) = ([200, 0, 0, 255], [0, 0, 200, 255]);
        let nobody = || -> Option<Image> { panic!("the game's own is not needed") };
        let at = |of: &Image, i: u32| of.get(i % 4, i / 4);
        // Grass over earth: what is dyed is fully there, and the rest not at all.
        let grass = together(vec![(How::Opaque, Some(one(red, 0..16))), (How::Same, Some(one(blue, 0..4)))], nobody).unwrap();
        assert_eq!([at(&grass, 1), at(&grass, 9)], [[0, 0, 200, 255], [200, 0, 0, 0]]);
        // Leather, and what is not dyed of it.
        let cap = together(vec![(How::Dyed, Some(one(red, 0..8))), (How::Undyed, Some(one(blue, 6..10)))], nobody).unwrap();
        assert_eq!([at(&cap, 1), at(&cap, 7), at(&cap, 9), at(&cap, 15)], [[200, 0, 0, 255], [0, 0, 200, 3], [0, 0, 200, 3], [0; 4]]);
        // A dog's coat, and its collar.
        let dog = together(vec![(How::Solid, Some(one(red, 0..12))), (How::Dyed, Some(one(blue, 0..4)))], nobody).unwrap();
        assert_eq!([at(&dog, 1), at(&dog, 9)], [[0, 0, 200, 255], [200, 0, 0, 3]]);
        // What the pack does not have is as in the game, as large as the rest of it.
        let own = || Some(Image { w: 2, h: 2, rgba: [[9, 9, 9, 255], [9, 9, 9, 255], [7, 7, 7, 0], [7, 7, 7, 0]].concat() });
        let grass = together(vec![(How::Opaque, Some(one(red, 0..16))), (How::Same, None)], own).unwrap();
        assert_eq!([at(&grass, 1), at(&grass, 9)], [[9, 9, 9, 255], [200, 0, 0, 0]]);
        assert!(together(vec![(How::Opaque, Some(one(red, 0..16))), (How::Same, None)], || None).is_err());
        // Two halves, one below the other: their alpha says what is dyed.
        let own = || Some(Image { w: 1, h: 2, rgba: vec![1, 1, 1, 5, 2, 2, 2, 90] });
        let sheep = together(vec![(How::Lower, Some(one(red, 0..15))), (How::Upper, None)], own).unwrap();
        assert_eq!((sheep.w, sheep.h), (4, 8));
        assert_eq!([sheep.get(0, 0), sheep.get(0, 4), sheep.get(3, 7)], [[1, 1, 1, 5], [200, 0, 0, 90], [0; 4]]);
        // Both halves of a chest, there and back.
        let both = [spotted(64, 64), chest(&spotted(128, 64), Some(1))];
        let double = double_chest(&chest(&spotted(128, 64), Some(0)), &both[1]).unwrap();
        assert!(chest(&double, Some(1)) == both[1]);
        assert!(double_chest(&both[0], &spotted(32, 32)).is_none());
        // One painting on the sheet of all of them, and back: as fine as it is.
        let own = || Some(Image { w: 256, h: 256, rgba: [7, 7, 7, 255].repeat(256 * 256) });
        let at = [How::At([0, 0, 1, 1]), How::At([4, 2, 2, 1])];
        let all = together(vec![(at[0], None), (at[1], Some(spotted(64, 32)))], own).unwrap();
        assert_eq!((all.w, all.h, all.get(0, 0)), (512, 512, [7, 7, 7, 255]));
        assert!(at[1].java(all.clone()) == spotted(64, 32) && at[0].java(all).rgba == [7, 7, 7, 255].repeat(32 * 32));
        assert!(together(vec![(at[0], None), (at[1], Some(spotted(64, 32)))], || None).is_err());
        // Half as wide, and back.
        let wide = How::Wide.java(spotted(16, 16));
        assert!((wide.w, wide.h, wide.get(16, 0)) == (32, 16, [0; 4]) && How::Wide.bedrock(wide) == spotted(16, 16));
        // How clear water is.
        let water = Image { w: 1, h: 1, rgba: vec![1, 2, 3, 240] };
        assert!(How::Water.java(water.clone()).rgba[3] == 180 && How::Water.bedrock(How::Water.java(water.clone())) == water);
    }

    #[test]
    fn a_whole_pack_is_made_for_bedrock_as_well() {
        let given: HashMap<&str, Image> = HashMap::from([
            ("block/oak_planks", spotted(16, 16)),
            ("block/stone", spotted(16, 48)),
            ("block/oak_leaves", spotted(20, 20)),
            ("block/dirt", spotted(16, 20)),
            ("entity/rabbit/rabbit_white", spotted(64, 32)),
            ("entity/rabbit/rabbit_caerbannog", spotted(32, 32)),
            ("block/grass_block_side", spotted(16, 16)),
            ("block/grass_block_side_overlay", spotted(16, 16)),
            ("gui/nothing", spotted(16, 16)),
        ]);
        let names: Vec<&str> = given.keys().copied().collect();
        let made = bedrock_files(&names, &|name| Some((given.get(name)?.encode_png(), None)));
        let of = |path: &str| made.files.iter().find(|(p, _)| p == path).map(|(_, b)| super::image(b).unwrap());
        assert!(of("textures/blocks/planks_oak.png").unwrap() == given["block/oak_planks"]);
        // (Nothing says how it moves: the first of them.)
        assert!(of("textures/blocks/stone.png").unwrap() == rows(&given["block/stone"], 0, 16));
        assert_eq!(of("textures/blocks/leaves_oak.tga").map(|i| (i.w, i.h)), Some((32, 32)));
        // (Of two that are one there, the one that is called like it.)
        assert!(of("textures/entity/rabbit/rabbit_white.png").unwrap() == given["entity/rabbit/rabbit_white"]);
        assert!(of("textures/blocks/grass_side.tga").is_some());
        assert_eq!((made.files.len(), made.notes.len(), made.books.len()), (5, 1, 0), "{:?}", made.notes);
        assert!(made.notes[0].contains("textures/blocks/dirt") && made.notes[0].contains("16x20"));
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
            for how in [How::Chest, How::ChestLeft, How::ChestRight, How::Pad, How::Wide, How::Over, How::Upper, How::Lower, How::Turn, How::Water] {
                let of = how.java(spotted(w, h));
                assert_eq!(of.rgba.len(), (of.w * of.h * 4) as usize);
                how.bedrock(spotted(w, h));
            }
        }
    }
}
