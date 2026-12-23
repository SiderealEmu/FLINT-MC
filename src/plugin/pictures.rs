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
//! Checked against the code of the 26.4.1 client: the title is drawn at half the screen's
//! width minus half its own (nothing here: every pen move is taken back), 3 pixels from the
//! top, and a glyph of a bitmap font starts `7 - ascent` below that and moves the pen by
//! its width plus one.

pub mod bedrock;

use super::content::JavaFiles;
use super::{ScreenCorner, ScreenPicture};
use crate::nbt::{Compound, Tag};
use crate::skin::image::Image;
use crate::text::Text;
use std::collections::BTreeMap;
use uuid::Uuid;

const FONT: &str = "flint:picture";
/// The bar colour that is blank in a pack with pictures (yellow), and what a bar of that
/// colour is shown as instead (white).
pub const BLANK_BAR: u8 = 4;
pub const BLANK_BAR_SHOWN: u8 = 6;
/// The biggest picture, the furthest from the top, and the most colours.
const SIDE: u8 = 96;
const DOWN: u8 = 64;
const COLORS: usize = 128;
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
    let mut providers = vec![serde_json::json!({ "type": "space", "advances": moves })];
    for row in 0..SIDE as usize + DOWN as usize {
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
    if p.y > DOWN {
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

fn solid(argb: u32) -> bool {
    argb >> 31 == 1
}

/// The line of text that draws (checked) pictures, a later one over the ones before.
pub fn text<'a>(pictures: impl Iterator<Item = &'a ScreenPicture>) -> Text {
    let mut parts = Vec::new();
    let mut at = 0i32;
    for p in pictures {
        draw(p, &mut at, &mut parts);
    }
    // Back to where it began: a title without a width stands on the middle of the screen.
    let mut s = String::new();
    go(&mut s, &mut at, 0);
    parts.push(part(s, None));
    let mut root = Compound::new();
    root.insert("text", Tag::String(String::new()));
    root.insert("font", Tag::String(FONT.into()));
    root.insert("shadow_color", Tag::Int(0));
    root.insert("extra", Tag::List(10, parts));
    Text(Tag::Compound(root))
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

/// Add the pieces of text that draw one picture, with the pen at `at` before and after.
fn draw(p: &ScreenPicture, at: &mut i32, parts: &mut Vec<Tag>) {
    let (w, h) = (p.width as usize, p.height as usize);
    let left = match p.corner {
        ScreenCorner::TopLeft => -HALF + p.x.clamp(-1000, 1000),
        ScreenCorner::Top => p.x.clamp(-1000, 1000) - w as i32 / 2,
        ScreenCorner::TopRight => HALF - p.x.clamp(-1000, 1000) - w as i32,
    };
    let mut done = vec![false; w * h];
    // By colour, so each is named once.
    let mut lines: BTreeMap<u32, Vec<(usize, usize, usize, usize)>> = BTreeMap::new();
    for y in 0..h {
        for x in 0..w {
            let c = p.pixels[y * w + x];
            if done[y * w + x] || !solid(c) {
                continue;
            }
            let c = c & 0xff_ffff;
            let same = |done: &[bool], x: usize, y: usize| !done[y * w + x] && solid(p.pixels[y * w + x]) && p.pixels[y * w + x] & 0xff_ffff == c;
            // How far the colour runs in each row from here, never further than above.
            let mut run = w - x;
            let mut best = (0, 0, 0);
            let mut deep = 0;
            for (hi, bh) in HEIGHTS.iter().enumerate().rev() {
                if y + bh > h {
                    break;
                }
                while deep < *bh {
                    run = (0..run).take_while(|i| same(&done, x + i, y + deep)).count();
                    deep += 1;
                }
                let Some(wi) = WIDTHS.iter().position(|bw| *bw <= run) else { break };
                if WIDTHS[wi] * bh > best.0 {
                    best = (WIDTHS[wi] * bh, wi, hi);
                }
            }
            let (_, wi, hi) = best;
            for j in y..y + HEIGHTS[hi] {
                done[j * w + x..j * w + x + WIDTHS[wi]].fill(true);
            }
            lines.entry(c).or_default().push((x, y, wi, hi));
        }
    }
    for (color, list) in lines {
        let mut s = String::with_capacity(list.len() * 5);
        for (x, y, wi, hi) in list {
            go(&mut s, at, left + x as i32);
            s.push(block(p.y as usize + y, hi, wi));
            *at += WIDTHS[wi] as i32 + 1;
        }
        parts.push(part(s, Some(color)));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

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
                    at += n as i32 - 0x100 - MOVE;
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
                assert_eq!(line.chars().count(), WIDTHS.len());
                for c in line.chars() {
                    assert!(seen.insert(c), "{c:?} twice");
                }
            }
        }
        assert_eq!(seen.len(), 256 + 160 * 24);
        let img = Image::decode_png(&f.0["assets/flint/textures/font/blocks.png"]).unwrap();
        assert_eq!((img.w, img.h), (192, 64));
    }
}
