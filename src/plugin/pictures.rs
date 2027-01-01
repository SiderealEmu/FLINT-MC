//! Pictures plugins put on a player's screen (`show-picture`), for Java clients. (Bedrock's:
//! `bedrock`.)
//!
//! A Java game shows no picture a server sends, but it shows text, in any font of its
//! resource packs, anywhere glyphs can be pushed to. So the pack holds a font whose
//! characters are blocks of solid white, 1 to 32 pixels wide and 1 to 8 high, one set for
//! every row of the screen they may start in, and blanks that move the pen by any distance,
//! backwards too. A picture is then a line of coloured text: for each colour, a pen move
//! and a block for every rectangle of it. The line is the title of a boss bar, the one text
//! that stays at the top of the screen until it is taken away, measured from the middle.
//!
//! The bar under the title must not show, and a bar's look is chosen from seven colours, so
//! one of them goes: in a pack with pictures the yellow bar is blank, and a yellow bar
//! meant to be seen (`/bossbar`, a plugin's) goes to those clients as a white one.
//!
//! The colour that covers the whole screen (`fade-screen`) is the title of another such bar: one
//! character of a font of its own, thousands of pixels wide and high, whose picture is a strip of
//! white squares, one for each strength from hardly there to solid.
//!
//! A picture that fills the screen (`show-full-picture`) is drawn in the same way, by a bar of
//! its own that is the only one while it is there (`java::conn::bossbars`). What it leaves of
//! the screen at the sides and below is covered with squares thousands of pixels wide.
//!
//! Checked against the code of the 26.4.1 client: the title is drawn at half the screen's
//! width minus half its own (nothing here: every pen move is taken back), 3 pixels from the
//! top, and a glyph of a bitmap font starts `7 - ascent` below that and moves the pen by
//! its width plus one.

pub mod bedrock;

use super::content::JavaFiles;
use super::{FullPicture, ScreenCorner, ScreenPicture};
use crate::game::command_out::BossOp;
use crate::nbt::{Compound, Tag};
use crate::skin::image::Image;
use crate::text::Text;
use uuid::Uuid;

const FONT: &str = "flint:picture";
/// The bar colour that is blank in a pack with pictures (yellow), and what a bar of that
/// colour is shown as instead (white).
pub const BLANK_BAR: u8 = 4;
pub const BLANK_BAR_SHOWN: u8 = 6;
/// The biggest picture, the furthest from the top, and the most colours.
const SIDE: u8 = 96;
const DOWN: u8 = 64;
pub const COLORS: usize = 128;
/// How many rows of the screen a block can start in: all that small pictures reach, and all of the
/// lowest window the game makes (240).
const ROWS: usize = 240;
/// The biggest picture that fills the screen, in pixels of the interface. The sides of the widest
/// ones are outside of narrow windows.
const FULL: [usize; 2] = [480, ROWS];
/// The most pixels Bedrock is sent of one: each is a character there.
const FULL_BEDROCK: [usize; 2] = [240, 135];
/// What is around it.
pub const AROUND: u32 = 0x0c_0d10;
/// The squares that cover it: one as far up as down from the top, one from the last row down.
const WALL: char = '\u{200}';
const FLOOR: char = '\u{201}';
/// Long pen moves: 256 pixels, and twice as far each, to the left and then to the right.
const LEAPS: u32 = 0x210;
/// How many bytes of one text there may be (the game's format counts them in 16 bits).
const MOST: usize = 60_000;
/// Sizes of the blocks.
const WIDTHS: [usize; 6] = [32, 16, 8, 4, 2, 1];
const HEIGHTS: [usize; 4] = [8, 4, 2, 1];
/// How tall a glyph's cell is: at least as tall as the biggest ascent (10, for the row at
/// the very top), which the game asks for.
const CELL: u32 = 16;
/// From the middle of the screen to its side. At the GUI scale the game picks by itself a
/// 16:9 window is 427 to 480 pixels wide whatever its size: this keeps the picture on
/// the narrowest and close to the corner on the widest.
const HALF: i32 = 211;
/// Pen moves of one character reach this far.
const MOVE: i32 = 128;

/// The boss bar that carries all the pictures of a player: an id nothing else has. One bar
/// for all of them, and always the client's first (`java::conn::bossbars`), because each
/// bar is drawn below the one before.
pub const BAR: Uuid = Uuid::from_u128(0xF117_B1C7_BA25_0000_0000_0000_0000_0000);

pub fn is_picture(bar: &Uuid) -> bool {
    *bar == BAR
}

/// What becomes of that bar when these (checked) pictures are what a player is shown, `there`:
/// whether the client has it. The text takes a while to make, so the connection does it and not
/// the simulation.
pub fn change(pictures: &[ScreenPicture], there: bool) -> Option<BossOp> {
    match (pictures, there) {
        ([], _) => there.then_some(BossOp::Remove),
        (_, true) => Some(BossOp::Name(text(pictures.iter()))),
        (_, false) => Some(BossOp::Add { name: text(pictures.iter()), progress: 0.0, color: BLANK_BAR, style: 0, flags: 0 }),
    }
}

pub fn same(a: &ScreenPicture, b: &ScreenPicture) -> bool {
    (a.width, a.height, a.corner as u8, a.x, a.y) == (b.width, b.height, b.corner as u8, b.x, b.y) && a.pixels == b.pixels
}

/// Whether a picture lies over the hearts or the hunger bar, or beside the hotbar.
pub fn on_a_bar(p: &ScreenPicture) -> bool {
    room(p.corner).is_some()
}

/// How wide and high a place at the lower edge of the screen is. None for the corners at the top.
pub fn room(corner: ScreenCorner) -> Option<[u8; 2]> {
    match corner {
        ScreenCorner::Hearts | ScreenCorner::HungerBar => Some(BAR_SIZE),
        ScreenCorner::BesideHotbar => Some(BESIDE_SIZE),
        ScreenCorner::TopLeft | ScreenCorner::Top | ScreenCorner::TopRight => None,
    }
}

/// The row of hearts and that of drumsticks: their size, how far their upper left corners are from
/// the middle of the screen, and in which row of the font they begin when it is written above the
/// hotbar. (`Gui`: the rows are 39 pixels from the bottom, that text's line 72 and not 3 from the top.)
pub const BAR_SIZE: [u8; 2] = [81, 9];
const HEARTS_LEFT: i32 = -91;
const HUNGER_LEFT: i32 = 10;
const BAR_ROW: usize = 72 - 39 + 3;
/// The place beside the hotbar, which ends 91 pixels from the middle and is 22 high.
pub const BESIDE_SIZE: [u8; 2] = [34, 16];
const BESIDE_LEFT: i32 = 97;
const BESIDE_ROW: usize = 72 - 20 + 3;

/// The boss bar that carries a picture over the whole screen.
pub const FULL_BAR: Uuid = Uuid::from_u128(0xF117_B1C7_BA27_0000_0000_0000_0000_0000);

/// The boss bar that carries the colour over the screen. It covers all of it wherever it stands
/// among the bars, and those that stand above it too.
pub const FADE: Uuid = Uuid::from_u128(0xF117_B1C7_BA26_0000_0000_0000_0000_0000);
const FADE_FONT: &str = "flint:fade";
/// How many strengths the colour has.
pub const FADES: u32 = 32;
/// The side of the square, in the pixels of the game's interface. Its middle is at that of the
/// screen's upper edge, and no screen has more of them than half its side.
const COVER: i32 = 8192;
/// Pen moves from the middle to the square's left edge and, from behind it, back.
const FADE_START: char = '\u{100}';
const FADE_END: char = '\u{101}';

/// The character of a strength, 1 to `FADES`.
fn strength(s: u32) -> char {
    char::from_u32(0x4E00 + s).unwrap_or(' ')
}

/// The line of text that covers the screen with a colour, `s` of `FADES` strong.
pub fn fade(color: u32, s: u32) -> Text {
    let mut root = Compound::new();
    let text = if s == 0 { String::new() } else { [FADE_START, strength(s.min(FADES)), FADE_END].iter().collect() };
    root.insert("text", Tag::String(text));
    root.insert("font", Tag::String(FADE_FONT.into()));
    root.insert("shadow_color", Tag::Int(0));
    root.insert("color", Tag::String(format!("#{:06x}", color & 0xff_ffff)));
    Text(Tag::Compound(root))
}

fn fade_files(zip: &mut dyn JavaFiles) {
    const CELL: u32 = 8;
    let mut strip = Image::new(CELL * FADES, CELL);
    for (x, y) in (0..CELL).flat_map(|y| (0..CELL * FADES).map(move |x| (x, y))) {
        let s = x / CELL + 1;
        strip.set(x, y, [255, 255, 255, (s * 255 / FADES) as u8]);
    }
    zip.file("assets/flint/textures/font/fade.png", &strip.encode_png());
    let chars: String = (1..=FADES).map(strength).collect();
    let font = serde_json::json!({ "providers": [
        { "type": "space", "advances": { FADE_START.to_string(): -COVER / 2, FADE_END.to_string(): COVER / 2 - COVER - 1 } },
        { "type": "bitmap", "file": "flint:font/fade.png", "height": COVER, "ascent": COVER / 2, "chars": [chars] },
    ] });
    zip.file("assets/flint/font/fade.json", &serde_json::to_vec(&font).unwrap_or_default());
}

/// The character that moves the pen by `d` (-128 to 127) pixels. Latin letters: text that
/// no client reorders or shapes.
fn pen(d: i32) -> char {
    char::from_u32(0x100 + (d + MOVE) as u32).unwrap_or(' ')
}

/// The character of the block of size (`w`, `h`: places in `WIDTHS`, `HEIGHTS`) whose top is
/// in `row` of the screen.
fn block(row: usize, h: usize, w: usize) -> char {
    char::from_u32(0x4E00 + (row * HEIGHTS.len() * WIDTHS.len() + h * WIDTHS.len() + w) as u32).unwrap_or(' ')
}

/// What the Java pack needs to draw pictures.
pub fn java_files(zip: &mut dyn JavaFiles) {
    let (cols, rows) = (WIDTHS.len() as u32, HEIGHTS.len() as u32);
    let mut blocks = Image::new(cols * 32, rows * CELL);
    for (j, h) in HEIGHTS.iter().enumerate() {
        for (i, w) in WIDTHS.iter().enumerate() {
            for (x, y) in (0..*h).flat_map(|y| (0..*w).map(move |x| (x, y))) {
                blocks.set(i as u32 * 32 + x as u32, j as u32 * CELL + y as u32, [255; 4]);
            }
        }
    }
    zip.file("assets/flint/textures/font/blocks.png", &blocks.encode_png());
    let moves: serde_json::Map<String, serde_json::Value> = (-MOVE..MOVE).map(|d| (pen(d).to_string(), d.into())).collect();
    let mut moves = moves;
    moves.extend((0..6).flat_map(|n| [(leap(n, true), -(256 << n)), (leap(n, false), 256 << n)]).map(|(c, d): (char, i32)| (c.to_string(), d.into())));
    let mut providers = vec![serde_json::json!({ "type": "space", "advances": moves })];
    for (square, ascent) in [(WALL, COVER / 2), (FLOOR, 10 - ROWS as i32)] {
        providers.push(serde_json::json!({ "type": "bitmap", "file": "flint:font/square.png", "height": COVER, "ascent": ascent, "chars": [square.to_string()] }));
    }
    let mut square = Image::new(8, 8);
    (0..64).for_each(|i| square.set(i % 8, i / 8, [255; 4]));
    zip.file("assets/flint/textures/font/square.png", &square.encode_png());
    for row in 0..ROWS {
        let chars: Vec<String> = (0..HEIGHTS.len()).map(|h| (0..WIDTHS.len()).map(|w| block(row, h, w)).collect()).collect();
        providers.push(serde_json::json!({ "type": "bitmap", "file": "flint:font/blocks.png", "height": CELL, "ascent": 10 - row as i32, "chars": chars }));
    }
    zip.file("assets/flint/font/picture.json", &serde_json::to_vec(&serde_json::json!({ "providers": providers })).unwrap_or_default());
    fade_files(zip);
    let blank = Image::new(182, 5).encode_png();
    for part in ["background", "progress"] {
        zip.file(&format!("assets/minecraft/textures/gui/sprites/boss_bar/yellow_{part}.png"), &blank);
    }
}

/// What is wrong with a picture, if anything.
pub fn check(p: &ScreenPicture) -> Result<(), String> {
    if p.width == 0 || p.height == 0 || p.width > SIDE || p.height > SIDE {
        return Err(format!("a picture is 1 to {SIDE} pixels wide and high, not {}x{}", p.width, p.height));
    }
    let n = p.width as usize * p.height as usize;
    if p.pixels.len() != n {
        return Err(format!("{}x{} is {n} pixels, not {}", p.width, p.height, p.pixels.len()));
    }
    if let Some(room) = room(p.corner) {
        let [w, h] = room.map(i32::from);
        if p.x < 0 || p.x > w || p.x + i32::from(p.width) > w || i32::from(p.y) + i32::from(p.height) > h {
            return Err(format!("a picture there lies within {w}x{h} pixels, not {}x{} at {} {}", p.width, p.height, p.x, p.y));
        }
    } else if p.y > DOWN {
        return Err(format!("a picture starts at most {DOWN} pixels from the top, not {}", p.y));
    }
    let mut colors: Vec<u32> = p.pixels.iter().filter(|c| solid(**c)).map(|c| c & 0xff_ffff).collect();
    colors.sort_unstable();
    colors.dedup();
    if colors.len() > COLORS {
        return Err(format!("a picture has at most {COLORS} colours, not {}", colors.len()));
    }
    Ok(())
}

/// The same for one that fills the screen of a Java player, or of a Bedrock player.
pub fn check_full(p: &FullPicture, bedrock: bool) -> Result<(), String> {
    let (w, h, scale) = (p.width as usize, p.height as usize, p.scale as usize);
    if bedrock {
        let [most_w, most_h] = FULL_BEDROCK;
        if scale != 2 || w > most_w || h > most_h {
            return Err(format!("for Bedrock a full picture has a scale of 2 and up to {most_w}x{most_h} pixels, not {w}x{h} at {scale}"));
        }
    } else if ![1, 2, 4].contains(&scale) {
        return Err(format!("a pixel is 1, 2 or 4 pixels of the interface wide, not {scale}"));
    } else if w * scale > FULL[0] || h * scale > FULL[1] {
        return Err(format!("a full picture covers up to {}x{} pixels of the interface, not {}x{}", FULL[0], FULL[1], w * scale, h * scale));
    }
    if w == 0 || h == 0 {
        return Err("a picture has at least one pixel".into());
    }
    if p.pixels.len() != w * h {
        return Err(format!("{w}x{h} is {} pixels, not {}", w * h, p.pixels.len()));
    }
    // (There are a hundred thousand pixels, ten times a second, and next to most is another like it.)
    let (mut colors, mut last) = (Vec::with_capacity(COLORS + 1), None);
    for c in p.pixels.iter().map(|c| c & 0xff_ffff) {
        if last == Some(c) {
            continue;
        }
        last = Some(c);
        if let Err(at) = colors.binary_search(&c) {
            colors.insert(at, c);
            if colors.len() > COLORS {
                return Err(format!("a picture has at most {COLORS} colours"));
            }
        }
    }
    Ok(())
}

pub fn solid(argb: u32) -> bool {
    argb >> 31 == 1
}

/// The text above the hotbar that draws the (checked) pictures over the bars, together with what is
/// written there, `words` wide. That text stands in the middle, so its half has to be known.
pub fn low_text(pictures: &[ScreenPicture], words: Option<(&Text, i32)>) -> Text {
    let mut parts = Vec::new();
    // Behind the words, which begin half their width (cut to a whole pixel) left of the middle.
    let end = words.map_or(0, |(_, wide)| wide - wide / 2);
    let mut at = end;
    for p in pictures {
        let (left, row) = match p.corner {
            ScreenCorner::Hearts => (HEARTS_LEFT, BAR_ROW),
            ScreenCorner::BesideHotbar => (BESIDE_LEFT, BESIDE_ROW),
            _ => (HUNGER_LEFT, BAR_ROW),
        };
        draw(&Grid { width: p.width as usize, height: p.height as usize, pixels: &p.pixels, scale: 1 }, left + p.x, row + p.y as usize, &mut at, &mut parts);
    }
    let marks = line(parts, at, end);
    let Some((words, _)) = words else { return marks };
    let mut root = Compound::new();
    root.insert("text", Tag::String(String::new()));
    let words = match &words.0 {
        Tag::String(s) => part(s.clone(), None),
        t => t.clone(),
    };
    root.insert("extra", Tag::List(10, vec![words, marks.0]));
    Text(Tag::Compound(root))
}

/// The line of text that draws (checked) pictures, a later one over the ones before.
pub fn text<'a>(pictures: impl Iterator<Item = &'a ScreenPicture>) -> Text {
    let mut parts = Vec::new();
    let mut at = 0i32;
    for p in pictures {
        let w = p.width as i32;
        let left = match p.corner {
            ScreenCorner::Hearts | ScreenCorner::HungerBar | ScreenCorner::BesideHotbar => continue,
            ScreenCorner::TopLeft => -HALF + p.x.clamp(-1000, 1000),
            ScreenCorner::Top => p.x.clamp(-1000, 1000) - w / 2,
            ScreenCorner::TopRight => HALF - p.x.clamp(-1000, 1000) - w,
        };
        draw(&Grid { width: p.width as usize, height: p.height as usize, pixels: &p.pixels, scale: 1 }, left, p.y as usize, &mut at, &mut parts);
    }
    line(parts, at, 0)
}

/// The same for a (checked) picture that fills the screen: it begins at the very top, in the
/// middle, and all around it is dark.
pub fn full_text(p: &FullPicture) -> Text {
    let scale = p.scale as usize;
    let (w, h) = ((p.width as usize * scale) as i32, p.height as usize * scale);
    let (left, right) = (-w / 2, w - w / 2);
    let (mut at, mut s) = (0i32, String::new());
    for (square, x) in [(WALL, left - COVER), (WALL, right), (FLOOR, -COVER / 2)] {
        leap_to(&mut s, &mut at, x);
        s.push(square);
        at += COVER + 1;
    }
    // What is left between the picture and the floor, in the blocks of pictures.
    for row in (h..ROWS).step_by(HEIGHTS[0]) {
        let mut x = left;
        for (wi, bw) in WIDTHS.iter().enumerate() {
            while right - x >= *bw as i32 {
                leap_to(&mut s, &mut at, x);
                let deep = HEIGHTS.iter().position(|bh| row + bh <= ROWS).unwrap_or(HEIGHTS.len() - 1);
                let mut y = row;
                for (hi, bh) in HEIGHTS.iter().enumerate().skip(deep) {
                    while y + bh <= ROWS.min(row + HEIGHTS[0]) {
                        leap_to(&mut s, &mut at, x);
                        s.push(block(y, hi, wi));
                        at += *bw as i32 + 1;
                        y += bh;
                    }
                }
                x += *bw as i32;
            }
        }
    }
    let mut parts = vec![part(s, Some(AROUND))];
    let opaque: Vec<u32> = p.pixels.iter().map(|c| c | 0xff00_0000).collect();
    draw(&Grid { width: p.width as usize, height: p.height as usize, pixels: &opaque, scale }, left, 0, &mut at, &mut parts);
    line(parts, at, 0)
}

/// The whole line, its pen brought back from `at` to where it began.
fn line(mut parts: Vec<Tag>, mut at: i32, began: i32) -> Text {
    // A title without a width stands on the middle of the screen.
    let mut s = String::new();
    go(&mut s, &mut at, began);
    parts.push(part(s, None));
    let mut root = Compound::new();
    root.insert("text", Tag::String(String::new()));
    root.insert("font", Tag::String(FONT.into()));
    root.insert("shadow_color", Tag::Int(0));
    root.insert("extra", Tag::List(10, parts));
    Text(Tag::Compound(root))
}

/// The character of a long pen move, `256 << n` pixels.
fn leap(n: u32, left: bool) -> char {
    char::from_u32(LEAPS + n * 2 + u32::from(!left)).unwrap_or(' ')
}

/// `go`, for ways across the screen and beyond.
fn leap_to(out: &mut String, at: &mut i32, to: i32) {
    while (to - *at).abs() >= 256 {
        let n = ((to - *at).unsigned_abs() / 256).ilog2().min(5);
        out.push(leap(n, to < *at));
        *at += (to - *at).signum() * (256 << n);
    }
    go(out, at, to);
}

/// Move the pen from `at` to `to`.
fn go(out: &mut String, at: &mut i32, to: i32) {
    while *at != to {
        let d = (to - *at).clamp(-MOVE, MOVE - 1);
        out.push(pen(d));
        *at += d;
    }
}

fn part(text: String, color: Option<u32>) -> Tag {
    let mut c = Compound::new();
    c.insert("text", Tag::String(text));
    if let Some(rgb) = color {
        c.insert("color", Tag::String(format!("#{rgb:06x}")));
    }
    Tag::Compound(c)
}

/// Pixels to draw, each `scale` (1, 2 or 4) pixels of the interface wide and high.
struct Grid<'a> {
    width: usize,
    height: usize,
    pixels: &'a [u32],
    scale: usize,
}

/// Add the pieces of text that draw one picture whose left top is at `left` from the middle and
/// `top` rows down, with the pen at `at` before and after.
fn draw(p: &Grid, left: i32, top: usize, at: &mut i32, parts: &mut Vec<Tag>) {
    let (w, h, scale) = (p.width, p.height, p.scale);
    // The blocks a whole number of these pixels wide and high, by how many.
    let widths: Vec<usize> = WIDTHS.iter().filter(|b| **b >= scale).map(|b| b / scale).collect();
    let heights: Vec<usize> = HEIGHTS.iter().filter(|b| **b >= scale).map(|b| b / scale).collect();
    // What is still to be drawn: the colours, 0 where nothing is or it is done.
    let mut rest: Vec<u32> = p.pixels.iter().map(|c| if solid(*c) { c | 0xff00_0000 } else { 0 }).collect();
    // The blocks, each a number that sorts them by colour, so each colour is named once, and
    // then from the top left.
    let mut blocks: Vec<u64> = Vec::with_capacity(w * h / 2);
    for y in 0..h {
        let mut x = 0;
        while x < w {
            let c = rest[y * w + x];
            if c == 0 {
                x += 1;
                continue;
            }
            // How far the colour runs in each row from here, never further than above.
            let mut run = widths[0].min(w - x);
            let mut best = (0, 0, 0);
            let mut deep = 0;
            for (hi, bh) in heights.iter().enumerate().rev() {
                if y + bh > h {
                    break;
                }
                while deep < *bh && run > 0 {
                    run = rest[(y + deep) * w + x..][..run].iter().take_while(|o| **o == c).count();
                    deep += 1;
                }
                let Some(wi) = widths.iter().position(|bw| *bw <= run) else { break };
                if widths[wi] * bh > best.0 {
                    best = (widths[wi] * bh, wi, hi);
                }
            }
            let (_, wi, hi) = best;
            for row in rest[y * w..].chunks_exact_mut(w).take(heights[hi]) {
                row[x..x + widths[wi]].fill(0);
            }
            blocks.push(((c & 0xff_ffff) as u64) << 40 | (y as u64) << 24 | (x as u64) << 8 | (wi as u64) << 4 | hi as u64);
            x += widths[wi];
        }
    }
    blocks.sort_unstable();
    for list in blocks.chunk_by(|a, b| a >> 40 == b >> 40) {
        let color = (list[0] >> 40) as u32;
        // (Two characters for most, of two and three bytes.)
        let mut s = String::with_capacity(list.len() * 5);
        for b in list {
            let (x, y, wi, hi) = ((b >> 8 & 0xffff) as usize, (b >> 24 & 0xffff) as usize, (b >> 4 & 15) as usize, (b & 15) as usize);
            if s.len() > MOST {
                parts.push(part(std::mem::take(&mut s), Some(color)));
            }
            leap_to(&mut s, at, left + (x * scale) as i32);
            s.push(block(top + y * scale, hi, wi));
            *at += WIDTHS[wi] as i32 + 1;
        }
        parts.push(part(s, Some(color)));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// How far a character that draws nothing moves the pen.
    fn pen_move(n: usize) -> i32 {
        match n.checked_sub(LEAPS as usize) {
            Some(k) => (256 << (k / 2)) * if k % 2 == 0 { -1 } else { 1 },
            None => n as i32 - 0x100 - MOVE,
        }
    }

    /// The pixels of a text above the hotbar that stands in the middle and begins with words so
    /// wide, by their place from the middle and the row of the font.
    pub fn draw_low(t: &Text, words: i32) -> Vec<(i32, i32)> {
        let c = t.0.as_compound().unwrap();
        let marks = if words == 0 { c } else { c.list("extra").unwrap()[1].as_compound().unwrap() };
        let mut at = words - words / 2;
        let mut out = Vec::new();
        for ch in marks.list("extra").unwrap().iter().flat_map(|p| p.as_compound().unwrap().str("text").unwrap().chars()) {
            if (ch as usize) < 0x4E00 {
                at += pen_move(ch as usize);
            } else {
                let n = ch as usize - 0x4E00;
                assert_eq!((HEIGHTS[n % 24 / 6], WIDTHS[n % 6]), (1, 1));
                out.push((at, (n / 24) as i32));
                at += 2;
            }
        }
        assert_eq!(at, words - words / 2, "nothing is any wider for it");
        out
    }

    /// The same for a picture over the whole screen: its pixels, which of the rest of the 240 rows
    /// below it is dark, and where the squares begin.
    pub fn draw_full(t: &Text) -> (BTreeMap<(i32, i32), u32>, Vec<(char, i32)>) {
        let c = t.0.as_compound().unwrap();
        let (mut out, mut squares, mut at) = (BTreeMap::new(), Vec::new(), 0);
        for part in c.list("extra").unwrap() {
            let part = part.as_compound().unwrap();
            let color = part.str("color").map(|c| u32::from_str_radix(&c[1..], 16).unwrap());
            for ch in part.str("text").unwrap().chars() {
                match ch {
                    WALL | FLOOR => {
                        assert_eq!(color, Some(AROUND));
                        squares.push((ch, at));
                        at += COVER + 1;
                    }
                    _ if (ch as usize) < 0x4E00 => at += pen_move(ch as usize),
                    _ => {
                        let n = ch as usize - 0x4E00;
                        let (row, h, w) = (n / 24, HEIGHTS[n % 24 / 6], WIDTHS[n % 6]);
                        for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
                            assert_eq!(out.insert((at + x as i32, (row + y) as i32), color.unwrap()), None, "no pixel is drawn twice");
                        }
                        at += w as i32 + 1;
                    }
                }
            }
        }
        assert_eq!(at, 0, "the line has no width");
        (out, squares)
    }

    #[test]
    fn a_full_picture_covers_the_screen() {
        let mut rng = fastrand::Rng::with_seed(11);
        for (width, height, scale) in [(480u16, 240u16, 1u8), (201, 99, 2), (31, 57, 4), (7, 3, 1)] {
            let n = width as usize * height as usize;
            let mut pixels: Vec<u32> = (0..n).map(|i| (i as u32 / 5 % 40) * 0x05_0301).collect();
            (0..n / 9).for_each(|_| pixels[rng.usize(..n)] = 0x33_4455);
            let p = FullPicture { width, height, scale, pixels };
            check_full(&p, false).unwrap();
            let (seen, squares) = draw_full(&full_text(&p));
            let (w, h, s) = (width as i32, height as i32, scale as i32);
            let left = -(w * s) / 2;
            assert_eq!(squares, [(WALL, left - COVER), (WALL, left + w * s), (FLOOR, -COVER / 2)]);
            for y in 0..ROWS as i32 {
                for x in 0..w * s {
                    let want = if y < h * s { p.pixels[(y / s * w + x / s) as usize] } else { AROUND };
                    assert_eq!(seen.get(&(left + x, y)), Some(&want), "{x} {y}");
                }
            }
            assert_eq!(seen.len(), ROWS * (w * s) as usize);
        }
    }

    #[test]
    fn wrong_full_pictures_are_refused() {
        let ok = FullPicture { width: 240, height: 120, scale: 2, pixels: vec![0; 240 * 120] };
        assert!(check_full(&ok, false).is_ok() && check_full(&ok, true).is_ok());
        // (What the guide says: Bedrock's screens are higher.)
        let high = FullPicture { height: 135, pixels: vec![0; 240 * 135], ..ok.clone() };
        assert!(check_full(&high, false).is_err() && check_full(&high, true).is_ok());
        assert!(check_full(&FullPicture { width: 0, pixels: vec![], ..ok.clone() }, true).is_err());
        assert!(check_full(&FullPicture { scale: 3, ..ok.clone() }, false).is_err());
        assert!(check_full(&FullPicture { scale: 4, ..ok.clone() }, false).is_err());
        assert!(check_full(&FullPicture { pixels: vec![0; 9], ..ok.clone() }, false).is_err());
        assert!(check_full(&FullPicture { pixels: (0..240 * 120).collect(), ..ok.clone() }, false).is_err());
        assert!(check_full(&FullPicture { scale: 1, ..ok }, true).is_err());
    }

    /// Draw the line as the client does: pixels by their place on the screen, from the
    /// middle, and where the pen ends.
    pub fn draw(t: &Text) -> (BTreeMap<(i32, i32), u32>, i32) {
        let c = t.0.as_compound().unwrap();
        assert_eq!((c.str("font"), c.int("shadow_color")), (Some(FONT), Some(0)));
        let (mut out, mut at) = (BTreeMap::new(), 0);
        for part in c.list("extra").unwrap() {
            let part = part.as_compound().unwrap();
            let color = part.str("color").map(|c| u32::from_str_radix(&c[1..], 16).unwrap());
            for ch in part.str("text").unwrap().chars() {
                let n = ch as usize;
                if n < 0x4E00 {
                    at += pen_move(n);
                    continue;
                }
                let n = n - 0x4E00;
                let (row, h, w) = (n / 24, HEIGHTS[n % 24 / 6], WIDTHS[n % 6]);
                for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
                    let old = out.insert((at + x as i32, (row + y) as i32), color.unwrap());
                    assert_eq!(old, None, "no pixel is drawn twice");
                }
                at += w as i32 + 1;
            }
        }
        (out, at)
    }

    #[test]
    fn the_text_draws_the_picture() {
        let mut rng = fastrand::Rng::with_seed(7);
        for (corner, x, y) in [(ScreenCorner::TopRight, 4, 4), (ScreenCorner::TopLeft, 0, 0), (ScreenCorner::Top, -7, 64)] {
            let (w, h) = (rng.usize(1..=96), rng.usize(1..=96));
            // Patches of a few colours, with holes.
            let mut pixels = vec![0u32; w * h];
            for _ in 0..60 {
                let c = if rng.u8(..5) == 0 { 0x10_2030 } else { 0xff00_0000 | rng.u32(..12) * 0x15_0a_07 };
                let (x0, y0) = (rng.usize(..w), rng.usize(..h));
                let (x1, y1) = ((x0 + rng.usize(1..30)).min(w), (y0 + rng.usize(1..30)).min(h));
                for yy in y0..y1 {
                    pixels[yy * w + x0..yy * w + x1].fill(c);
                }
            }
            let p = ScreenPicture { width: w as u8, height: h as u8, pixels: pixels.clone(), corner, x, y };
            check(&p).unwrap();
            let (seen, end) = draw(&text([&p].into_iter()));
            assert_eq!(end, 0, "the line has no width");
            let left = match corner {
                ScreenCorner::TopLeft => -HALF + x,
                ScreenCorner::Top => x - w as i32 / 2,
                ScreenCorner::TopRight => HALF - x - w as i32,
                _ => unreachable!(),
            };
            let want: BTreeMap<(i32, i32), u32> = (0..w * h)
                .filter(|i| pixels[*i] >> 31 == 1)
                .map(|i| ((left + (i % w) as i32, y as i32 + (i / w) as i32), pixels[i] & 0xff_ffff))
                .collect();
            assert_eq!(seen, want);
        }
    }

    #[test]
    fn one_line_draws_several_pictures() {
        let left = ScreenPicture { width: 3, height: 1, pixels: vec![0xff00_0001; 3], corner: ScreenCorner::TopLeft, x: 0, y: 0 };
        let right = ScreenPicture { pixels: vec![0xff00_0002; 3], corner: ScreenCorner::TopRight, y: 9, ..left.clone() };
        let (mut want, _) = draw(&text([&left].into_iter()));
        want.extend(draw(&text([&right].into_iter())).0);
        assert_eq!(want.len(), 6);
        assert_eq!(draw(&text([&left, &right].into_iter())), (want, 0));
    }

    #[test]
    fn wrong_pictures_are_refused() {
        let ok = ScreenPicture { width: 2, height: 2, pixels: vec![0xff00_0000; 4], corner: ScreenCorner::Top, x: 0, y: 0 };
        assert!(check(&ok).is_ok());
        assert!(check(&ScreenPicture { width: 97, ..ok.clone() }).is_err());
        assert!(check(&ScreenPicture { pixels: vec![0; 3], ..ok.clone() }).is_err());
        assert!(check(&ScreenPicture { y: 65, ..ok.clone() }).is_err());
        let many = ScreenPicture { width: 96, height: 2, pixels: (0..192).map(|i| 0xff00_0000 | i).collect(), ..ok };
        assert!(check(&many).is_err());
    }

    #[derive(Default)]
    struct Files(BTreeMap<String, Vec<u8>>);
    impl JavaFiles for Files {
        fn file(&mut self, name: &str, data: &[u8]) {
            assert!(self.0.insert(name.into(), data.to_vec()).is_none());
        }
    }

    #[test]
    fn the_font_holds_every_character_once_and_the_game_takes_it() {
        let mut f = Files::default();
        java_files(&mut f);
        let font: serde_json::Value = serde_json::from_slice(&f.0["assets/flint/font/picture.json"]).unwrap();
        let mut seen = std::collections::BTreeSet::new();
        for p in font["providers"].as_array().unwrap() {
            if p["type"] == "space" {
                seen.extend(p["advances"].as_object().unwrap().keys().map(|k| k.chars().next().unwrap()));
                continue;
            }
            // `BitmapProvider.Definition` refuses an ascent above the height.
            assert!(p["ascent"].as_i64() <= p["height"].as_i64());
            for line in p["chars"].as_array().unwrap() {
                let line = line.as_str().unwrap();
                // The two squares around a full picture have a file of their own.
                let square = p["file"] == "flint:font/square.png";
                assert_eq!(line.chars().count(), if square { 1 } else { WIDTHS.len() });
                for c in line.chars() {
                    assert!(seen.insert(c), "{c:?} twice");
                }
            }
        }
        assert_eq!(seen.len(), 256 + 12 + 2 + ROWS * 24);
        let img = Image::decode_png(&f.0["assets/flint/textures/font/blocks.png"]).unwrap();
        assert_eq!((img.w, img.h), (192, 64));
    }
}
