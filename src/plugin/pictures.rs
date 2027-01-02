//! Pictures plugins put on a player's screen (`show-picture`), for Java clients. (Bedrock's:
//! `bedrock`.)
//!
//! A Java game shows no picture a server sends, but it shows text, in any font of its
//! resource packs, anywhere glyphs can be pushed to. So the screen is cut into strips 8 pixels
//! high, and the pack holds a font for each. All have the same characters: white columns of 8
//! pixels of which some are there, in every pattern, 1 or 2 pixels wide, and wider ones where
//! the pattern is a plain bar; and blanks that move the pen by any distance, backwards too. A
//! picture is then a line of coloured text: for each strip it touches, for each colour there, a
//! walk from left to right. The line is the title of a boss bar, the one text that stays at the
//! top of the screen until it is taken away, measured from the middle.
//!
//! A map changes a few times a second, and then all of its text is sent again: with all of a big
//! server's plugins that was half of what a walking player got. So the text is made to be short
//! once it is packed. What is drawn later covers what was drawn before (the game draws the
//! characters of a text in their order, in every version), so the commonest colour of a strip is
//! laid down first as if it were all there is, and each after it may run on over pixels that
//! belong to those still to come: most columns are then one of few patterns. Nothing is ever drawn
//! where the picture is see-through. And the characters used most are those of one byte.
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
use std::cmp::Reverse;
use std::sync::LazyLock;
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
/// How many rows of the screen there is a font for: all that small pictures reach, and all of the
/// lowest window the game makes (240).
const ROWS: usize = 240;
/// How high a strip is.
const STRIP: usize = 8;
/// The biggest picture that fills the screen, in pixels of the interface. The sides of the widest
/// ones are outside of narrow windows.
const FULL: [usize; 2] = [480, ROWS];
/// The most pixels Bedrock is sent of one: each is a character there.
const FULL_BEDROCK: [usize; 2] = [240, 135];
/// What is around it.
pub const AROUND: u32 = 0x0c_0d10;
/// The squares that cover it: one as far up as down from the top, one from the last row down.
const WALL: char = '\u{1e00}';
const FLOOR: char = '\u{1e01}';
/// A letter that does nothing.
const STAY: char = '\u{1e02}';
/// How wide a column can be. Those of up to `ANY` pixels have every pattern, wider ones only bars.
const WIDTHS: [usize; 6] = [1, 2, 4, 8, 16, 32];
const ANY: usize = 2;
/// How tall a glyph's cell is: at least as tall as the biggest ascent (10, for the row at
/// the very top), which the game asks for.
const CELL: usize = 10;
/// In how many lines those of one width lie in their picture: there are 255 or 36.
const LINES: usize = 3;
/// From the middle of the screen to its side. At the GUI scale the game picks by itself a
/// 16:9 window is 427 to 480 pixels wide whatever its size: this keeps the picture on
/// the narrowest and close to the corner on the widest.
const HALF: i32 = 211;
/// Pen moves of one character reach this far, and long ones are 256 pixels and twice as far each.
const MOVE: i32 = 128;
const LEAPS: u32 = 6;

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

/// What a character of the strips' fonts does.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Sign {
    /// Moves the pen.
    Go(i32),
    /// Draws a column, the lowest bit of its pattern at the top, `WIDTHS[..]` wide, and moves the
    /// pen behind it and one further.
    Ink(usize, u8),
}

/// The characters, and which is which.
struct Signs {
    all: Vec<(char, Sign)>,
    go: [char; 2 * MOVE as usize],
    leap: [[char; 2]; LEAPS as usize],
    ink: [[char; 256]; WIDTHS.len()],
}

/// Whether the pattern is one bar, without a hole.
const fn bar(pattern: u8) -> bool {
    pattern != 0 && fill(pattern) == pattern
}

/// The pattern without its holes.
const fn fill(pattern: u8) -> u8 {
    if pattern == 0 { 0 } else { (0xff << pattern.trailing_zeros()) & (0xff >> pattern.leading_zeros()) }
}

fn signs() -> &'static Signs {
    static SIGNS: LazyLock<Signs> = LazyLock::new(|| {
        // Those of one byte go to what is used most in maps: the step back that puts one column
        // right beside the last, short ways, bars, and columns as high as the strip.
        let bars = || (1..=255u8).filter(|p| bar(*p));
        let often = [-1].into_iter().chain(1..=16).map(Sign::Go).chain(bars().map(|p| Sign::Ink(0, p)));
        let often = often.chain((1..WIDTHS.len()).map(|w| Sign::Ink(w, 255))).chain(bars().filter(|p| *p != 255).map(|p| Sign::Ink(1, p)));
        let columns = (0..WIDTHS.len()).flat_map(|w| (1..=255u8).filter(move |p| WIDTHS[w] <= ANY || bar(*p)).map(move |p| Sign::Ink(w, p)));
        let leaps = (0..LEAPS).flat_map(|n| [-(256 << n), 256 << n]);
        let mut seen = rustc_hash::FxHashSet::default();
        let signs = often.chain((-MOVE..MOVE).map(Sign::Go)).chain(columns).chain(leaps.map(Sign::Go)).filter(|s| seen.insert(*s));
        // Letters and marks of one and two bytes that no client reorders, shapes or reads as a colour.
        let chars = ('!'..='~').chain('\u{c0}'..='\u{2ff}').chain('\u{370}'..='\u{482}').chain('\u{48a}'..='\u{52f}');
        let mut out = Signs { all: chars.zip(signs).collect(), go: [' '; 2 * MOVE as usize], leap: [[' '; 2]; LEAPS as usize], ink: [[' '; 256]; WIDTHS.len()] };
        for (c, s) in &out.all {
            match *s {
                Sign::Go(d) if (-MOVE..MOVE).contains(&d) => out.go[(d + MOVE) as usize] = *c,
                Sign::Go(d) => out.leap[(d.unsigned_abs() / 256).ilog2() as usize][usize::from(d > 0)] = *c,
                Sign::Ink(w, p) => out.ink[w][p as usize] = *c,
            }
        }
        out
    });
    &SIGNS
}

/// The character that moves the pen by `d` (-128 to 127) pixels.
fn pen(d: i32) -> char {
    signs().go[(d + MOVE) as usize]
}

/// The font of a strip.
fn strip_font(strip: usize) -> String {
    format!("{FONT}/{strip}")
}

/// What the Java pack needs to draw pictures.
pub fn java_files(zip: &mut dyn JavaFiles) {
    let mut json = |name: &str, providers: Vec<serde_json::Value>| {
        zip.file(&format!("assets/flint/font/{name}.json"), &serde_json::to_vec(&serde_json::json!({ "providers": providers })).unwrap_or_default());
    };
    let moves: serde_json::Map<String, serde_json::Value> =
        signs().all.iter().filter_map(|(c, s)| if let Sign::Go(d) = s { Some((*c, *d)) } else { None }).chain([(STAY, 0)]).map(|(c, d)| (c.to_string(), d.into())).collect();
    json("picture/moves", vec![serde_json::json!({ "type": "space", "advances": moves })]);
    let moves = serde_json::json!({ "type": "reference", "id": format!("{FONT}/moves") });
    let squares = [(WALL, COVER / 2), (FLOOR, 10 - ROWS as i32)].map(|(square, ascent)| {
        serde_json::json!({ "type": "bitmap", "file": "flint:font/square.png", "height": COVER, "ascent": ascent, "chars": [square.to_string()] })
    });
    json("picture", [moves.clone()].into_iter().chain(squares).collect());
    let columns = |w: usize| signs().all.iter().filter_map(move |(c, s)| if let Sign::Ink(at, p) = s { (*at == w).then_some((*c, *p)) } else { None });
    for strip in 0..ROWS / STRIP {
        let ink = (0..WIDTHS.len()).map(|w| {
            let chars: Vec<char> = columns(w).map(|(c, _)| c).collect();
            let chars: Vec<String> = chars.chunks(chars.len() / LINES).map(|line| line.iter().collect()).collect();
            serde_json::json!({ "type": "bitmap", "file": format!("flint:font/columns_{}.png", WIDTHS[w]), "height": CELL, "ascent": 10 - (strip * STRIP) as i32, "chars": chars })
        });
        json(&format!("picture/{strip}"), [moves.clone()].into_iter().chain(ink).collect());
    }
    for (w, wide) in WIDTHS.iter().enumerate() {
        let line = columns(w).count() / LINES;
        let mut picture = Image::new((line * wide) as u32, (LINES * CELL) as u32);
        for (i, (_, pattern)) in columns(w).enumerate() {
            for (x, y) in (0..STRIP).filter(|y| pattern >> y & 1 == 1).flat_map(|y| (0..*wide).map(move |x| (x, y))) {
                picture.set((i % line * wide + x) as u32, (i / line * CELL + y) as u32, [255; 4]);
            }
        }
        zip.file(&format!("assets/flint/textures/font/columns_{wide}.png"), &picture.encode_png());
    }
    let mut square = Image::new(8, 8);
    (0..64).for_each(|i| square.set(i % 8, i / 8, [255; 4]));
    zip.file("assets/flint/textures/font/square.png", &square.encode_png());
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
    let mut root = said(String::new());
    let words = match &words.0 {
        Tag::String(s) => Tag::Compound(said(s.clone())),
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
    let (w, h) = ((p.width as usize * scale) as i32, p.height as usize);
    let (left, right) = (-w / 2, w - w / 2);
    let (mut at, mut s) = (0i32, String::new());
    for (square, x) in [(WALL, left - COVER), (WALL, right), (FLOOR, -COVER / 2)] {
        go(&mut s, &mut at, x);
        s.push(square);
        at += COVER + 1;
    }
    let mut parts = vec![part(s, AROUND)];
    // What is left between the picture and the floor is as dark (and cut off at the last row).
    let high = ROWS.div_ceil(scale);
    let mut pixels: Vec<u32> = p.pixels.iter().map(|c| c | 0xff00_0000).collect();
    pixels.resize(p.width as usize * high.max(h), AROUND | 0xff00_0000);
    draw(&Grid { width: p.width as usize, height: high.max(h), pixels: &pixels, scale }, left, 0, &mut at, &mut parts);
    line(parts, at, 0)
}

/// The whole line, its pen brought back from `at` to where it began. It begins and ends with a
/// letter: clients in languages written from right to left go by those.
fn line(mut parts: Vec<Tag>, mut at: i32, began: i32) -> Text {
    // A title without a width stands on the middle of the screen.
    let mut s = String::new();
    go(&mut s, &mut at, began);
    s.push(STAY);
    parts.push(Tag::Compound(said(s)));
    let mut root = said(STAY.into());
    root.insert("font", Tag::String(FONT.into()));
    root.insert("shadow_color", Tag::Int(0));
    root.insert("extra", Tag::List(10, parts));
    Text(Tag::Compound(root))
}

/// Move the pen from `at` to `to`.
fn go(out: &mut String, at: &mut i32, to: i32) {
    while (to - *at).abs() >= 256 {
        let n = ((to - *at).unsigned_abs() / 256).ilog2().min(LEAPS - 1);
        out.push(signs().leap[n as usize][usize::from(to > *at)]);
        *at += (to - *at).signum() * (256 << n);
    }
    while *at != to {
        let d = (to - *at).clamp(-MOVE, MOVE - 1);
        out.push(pen(d));
        *at += d;
    }
}

fn said(text: String) -> Compound {
    let mut c = Compound::new();
    c.insert("text", Tag::String(text));
    c
}

fn part(text: String, rgb: u32) -> Tag {
    let mut c = said(text);
    c.insert("color", Tag::String(format!("#{rgb:06x}")));
    Tag::Compound(c)
}

/// Pixels to draw, each `scale` (1, 2 or 4) pixels of the interface wide and high.
struct Grid<'a> {
    width: usize,
    height: usize,
    pixels: &'a [u32],
    scale: usize,
}

/// One colour of a picture.
struct Color {
    rgb: u32,
    /// How many pixels have it in all, and in this strip.
    all: u32,
    here: u32,
}

/// Add the pieces of text that draw one picture whose left top is at `left` from the middle and
/// `top` rows down, with the pen at `at` before and after.
fn draw(p: &Grid, left: i32, top: usize, at: &mut i32, parts: &mut Vec<Tag>) {
    let wide = p.width * p.scale;
    // The colours, and which each pixel has.
    const NONE: u8 = u8::MAX;
    let (mut colors, mut known) = (Vec::<Color>::new(), rustc_hash::FxHashMap::<u32, u8>::default());
    let mut last = (0, NONE);
    let which: Vec<u8> = (p.pixels.iter())
        .map(|argb| {
            if *argb != last.0 {
                let new = || {
                    colors.push(Color { rgb: *argb & 0xff_ffff, all: 0, here: 0 });
                    (colors.len() - 1) as u8
                };
                last = (*argb, if solid(*argb) { *known.entry(*argb & 0xff_ffff).or_insert_with(new) } else { NONE });
            }
            if let Some(c) = colors.get_mut(last.1 as usize) {
                c.all += 1;
            }
            last.1
        })
        .collect();
    // For each colour which pixels of the strip's columns have it, and which may be drawn over.
    let (mut has, mut free) = (vec![0u8; colors.len() * wide], vec![0u8; wide]);
    let rows = top..(top + p.height * p.scale).min(ROWS);
    for strip in rows.start / STRIP..rows.end.div_ceil(STRIP) {
        has.fill(0);
        free.fill(0);
        colors.iter_mut().for_each(|c| c.here = 0);
        for (bit, row) in (strip * STRIP..).take(STRIP).enumerate().filter(|(_, row)| rows.contains(row)) {
            let line = &which[(row - top) / p.scale * p.width..][..p.width];
            for (x, c) in line.iter().enumerate().filter(|(_, c)| **c != NONE) {
                colors[*c as usize].here += 1;
                for x in x * p.scale..(x + 1) * p.scale {
                    has[*c as usize * wide + x] |= 1 << bit;
                    free[x] |= 1 << bit;
                }
            }
        }
        // First the commonest here, then always in the same order, for shorter packed texts.
        let mut order: Vec<usize> = (0..colors.len()).filter(|c| colors[*c].here > 0).collect();
        order.sort_unstable_by_key(|c| (Reverse(colors[*c].all), colors[*c].rgb));
        let Some(first) = (0..order.len()).max_by_key(|i| (colors[order[*i]].here, Reverse(*i))) else { continue };
        order[..=first].rotate_right(1);
        let list = order.iter().map(|c| {
            let mut text = String::with_capacity(64);
            columns(*c == order[0], &has[c * wide..][..wide], &mut free, &mut text, at, left);
            part(text, colors[*c].rgb)
        });
        let list = list.collect();
        let mut all = said(String::new());
        all.insert("font", Tag::String(strip_font(strip)));
        all.insert("extra", Tag::List(10, list));
        parts.push(Tag::Compound(all));
    }
}

/// Draw one colour of a strip: at least the pixels it `has`, at most those that are `free`. After
/// it those it has are not free any more. The `first` one takes all it can get.
fn columns(first: bool, has: &[u8], free: &mut [u8], text: &mut String, at: &mut i32, left: i32) {
    let signs = signs();
    let mut x = 0;
    while let Some(next) = has[x..].iter().position(|h| *h != 0) {
        x += next;
        // The widest column more than half of which is wanted.
        let (mut wants, mut lets, mut wanted, mut best) = (0, 0xff, 0, (0, 0));
        let mut from = 0;
        for (w, wide) in WIDTHS.iter().enumerate() {
            let Some(more) = has.get(x + from..x + wide) else { break };
            for (h, f) in more.iter().zip(&free[x + from..]) {
                wants |= h;
                lets &= f;
                wanted += usize::from(*h != 0);
            }
            from = *wide;
            if wants & !lets != 0 {
                break;
            }
            let pattern = if first { lets } else { wants | fill(wants) & lets };
            if (first || wanted * 2 > *wide) && (*wide <= ANY || bar(pattern)) {
                best = (w, pattern);
            }
        }
        go(text, at, left + x as i32);
        text.push(signs.ink[best.0][best.1 as usize]);
        x += WIDTHS[best.0];
        *at += WIDTHS[best.0] as i32 + 1;
    }
    (free.iter_mut().zip(has)).for_each(|(f, h)| *f &= !h);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    /// What the game makes of a character: how far it moves the pen, and its white pixels, from
    /// the pen and from the row in which a boss bar's title has its first.
    struct Glyph {
        wide: i32,
        ink: Vec<(i32, i32)>,
    }

    /// The pack's fonts as the game reads them (`BitmapProvider`, `SpaceProvider`).
    fn fonts() -> &'static BTreeMap<String, BTreeMap<char, Glyph>> {
        static FONTS: LazyLock<BTreeMap<String, BTreeMap<char, Glyph>>> = LazyLock::new(|| {
            let mut files = Files::default();
            java_files(&mut files);
            let names = files.0.keys().filter_map(|f| f.strip_prefix("assets/flint/font/")?.strip_suffix(".json"));
            names.map(|name| (format!("flint:{name}"), font(&files, name))).collect()
        });
        &FONTS
    }

    fn font(files: &Files, name: &str) -> BTreeMap<char, Glyph> {
        let json: serde_json::Value = serde_json::from_slice(&files.0[&format!("assets/flint/font/{name}.json")]).unwrap();
        let mut out = BTreeMap::new();
        for p in json["providers"].as_array().unwrap() {
            let glyphs: Vec<(char, Glyph)> = match p["type"].as_str().unwrap() {
                "reference" => font(files, p["id"].as_str().unwrap().strip_prefix("flint:").unwrap()).into_iter().collect(),
                "space" => p["advances"].as_object().unwrap().iter().map(|(c, d)| (c.chars().next().unwrap(), Glyph { wide: d.as_i64().unwrap() as i32, ink: Vec::new() })).collect(),
                "bitmap" => {
                    let image = Image::decode_png(&files.0[&format!("assets/flint/textures/{}", p["file"].as_str().unwrap().strip_prefix("flint:").unwrap())]).unwrap();
                    let (high, ascent) = (p["height"].as_i64().unwrap() as i32, p["ascent"].as_i64().unwrap() as i32);
                    // `BitmapProvider.Definition` refuses an ascent above the height.
                    assert!(ascent <= high);
                    let lines: Vec<Vec<char>> = p["chars"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().chars().collect()).collect();
                    let cell = (image.w / lines[0].len() as u32, image.h / lines.len() as u32);
                    assert_eq!((cell.0 * lines[0].len() as u32, cell.1 * lines.len() as u32), (image.w, image.h));
                    let glyph = |(line, i): (usize, usize)| {
                        let white = |x: u32, y: u32| image.get(i as u32 * cell.0 + x, line as u32 * cell.1 + y)[3] != 0;
                        let wide = (0..cell.0).rev().find(|x| (0..cell.1).any(|y| white(*x, y))).map_or(0, |x| x as i32 + 1);
                        // (Those bigger than their picture are the squares, which are all white.)
                        if high != cell.1 as i32 {
                            return Glyph { wide: wide * (high / cell.1 as i32) + 1, ink: Vec::new() };
                        }
                        let ink = (0..cell.1).flat_map(|y| (0..cell.0).map(move |x| (x, y))).filter(|(x, y)| white(*x, *y));
                        Glyph { wide: wide + 1, ink: ink.map(|(x, y)| (x as i32, y as i32 + 10 - ascent)).collect() }
                    };
                    lines.iter().enumerate().flat_map(|(y, l)| l.iter().enumerate().map(move |(x, c)| (*c, (y, x)))).map(|(c, at)| (c, glyph(at))).collect()
                }
                other => panic!("{other}"),
            };
            for (c, g) in glyphs {
                assert!(out.insert(c, g).is_none(), "{name}: {c:?} twice");
            }
        }
        out
    }

    /// A screen on which the game draws one character after the other, each over those before.
    #[derive(Default)]
    struct Screen {
        at: i32,
        pixels: BTreeMap<(i32, i32), u32>,
        squares: Vec<(char, i32)>,
    }

    impl Screen {
        fn draw(&mut self, t: &Tag, font: &str, color: Option<u32>) {
            let c = t.as_compound().unwrap();
            let font = c.str("font").unwrap_or(font);
            let color = c.str("color").map(|c| u32::from_str_radix(&c[1..], 16).unwrap()).or(color);
            for ch in c.str("text").unwrap().chars() {
                let glyph = &fonts()[font][&ch];
                if [WALL, FLOOR].contains(&ch) {
                    assert_eq!(color, Some(AROUND));
                    self.squares.push((ch, self.at));
                }
                self.pixels.extend(glyph.ink.iter().map(|(x, y)| ((self.at + x, *y), color.unwrap())));
                self.at += glyph.wide;
            }
            c.list("extra").into_iter().flatten().for_each(|t| self.draw(t, font, color));
        }
    }

    /// All the characters of a text, in their order.
    fn chars(t: &Tag) -> String {
        let c = t.as_compound().unwrap();
        c.str("text").unwrap().to_string() + &c.list("extra").into_iter().flatten().map(chars).collect::<String>()
    }

    fn screen(t: &Text, at: i32) -> Screen {
        let c = t.0.as_compound().unwrap();
        assert_eq!((c.str("font"), c.int("shadow_color")), (Some(FONT), Some(0)));
        // (What clients go by that read from right to left.)
        let text = chars(&t.0);
        assert!(text.starts_with(char::is_alphabetic) && text.ends_with(char::is_alphabetic));
        let mut screen = Screen { at, ..Screen::default() };
        screen.draw(&t.0, "", None);
        screen
    }

    /// The pixels of a text above the hotbar that stands in the middle and begins with words so
    /// wide, by their place from the middle and the row of the font.
    pub fn draw_low(t: &Text, words: i32) -> Vec<(i32, i32)> {
        let marks = if words == 0 { t.clone() } else { Text(t.0.as_compound().unwrap().list("extra").unwrap()[1].clone()) };
        let screen = screen(&marks, words - words / 2);
        assert_eq!(screen.at, words - words / 2, "nothing is any wider for it");
        screen.pixels.into_keys().collect()
    }

    /// The same for a picture over the whole screen: its pixels, which of the rest of the 240 rows
    /// below it is dark, and where the squares begin.
    fn draw_full(t: &Text) -> (BTreeMap<(i32, i32), u32>, Vec<(char, i32)>) {
        let screen = screen(t, 0);
        assert_eq!(screen.at, 0, "the line has no width");
        (screen.pixels, screen.squares)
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
        let screen = screen(t, 0);
        (screen.pixels, screen.at)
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
    fn the_fonts_hold_every_character_and_the_game_takes_them() {
        let all = 256 + 2 * LEAPS as usize + 2 * 255 + 4 * 36;
        assert_eq!(signs().all.len(), all, "there are characters enough");
        let fonts = fonts();
        assert_eq!(fonts.len(), ROWS / STRIP + 3);
        for strip in 0..ROWS / STRIP {
            let font = &fonts[&strip_font(strip)];
            assert_eq!(font.len(), all + 1);
            for (c, sign) in &signs().all {
                let (wide, ink) = match *sign {
                    Sign::Go(d) => (d, BTreeSet::new()),
                    Sign::Ink(w, p) => {
                        let rows = (0..8).filter(|y| p >> y & 1 == 1).map(|y| (strip * STRIP + y) as i32);
                        (WIDTHS[w] as i32 + 1, rows.flat_map(|y| (0..WIDTHS[w] as i32).map(move |x| (x, y))).collect())
                    }
                };
                assert_eq!((font[c].wide, font[c].ink.iter().copied().collect()), (wide, ink), "{sign:?}");
            }
            // (A font's characters lie on pages of 256 by 256, a pixel apart. Some mods sort by page.)
            let room: usize = signs().all.iter().map(|(_, s)| if let Sign::Ink(w, _) = s { (WIDTHS[*w] + 1) * (CELL + 1) } else { 0 }).sum();
            assert!(room < 256 * 256 * 3 / 4, "{room}");
        }
        assert_eq!((fonts[FONT][&STAY].wide, fonts[FONT][&WALL].wide, fonts[FONT][&FLOOR].wide), (0, COVER + 1, COVER + 1));
    }

    /// What goes over the line: a piece of a map as the maps plugin draws them, with paths one
    /// pixel wide, patches of ground and a frame.
    #[test]
    fn a_map_is_a_short_text() {
        let mut rng = fastrand::Rng::with_seed(3);
        let (w, h) = (70usize, 77usize);
        let height = |x: usize, y: usize| 2.0 + ((x as f32 / 9.0).sin() + (y as f32 / 7.0).cos() + (x as f32 / 3.1 + y as f32 / 4.3).sin() * 0.6) * 2.0;
        let pixels: Vec<u32> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let frame = x < 2 || y < 2 || x >= w - 2 || y >= h - 2;
                if frame { 0xff0c_0d10 } else { 0xff4f_662d + (height(x, y) as u32 * 0x0a_0b06 + u32::from(rng.u8(..6) == 0) * 0x05_0603) }
            })
            .collect();
        let t = text([&ScreenPicture { width: w as u8, height: h as u8, pixels, corner: ScreenCorner::TopRight, x: 3, y: 3 }].into_iter());
        let mut out = Vec::new();
        crate::nbt::write_network(&t.0, &mut out);
        assert!(out.len() < 7000, "{}", out.len());
    }
}
