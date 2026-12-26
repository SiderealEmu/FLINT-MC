//! Signs in texts, for Bedrock's players. Java's resource packs bring fonts in which a character is any picture (`font/icons.json`),
//! or none at all but a step to the left, and a text may name a picture outright (`{sprite: "item/apple"}`). Bedrock's game has one
//! font, and a pack may give it pages of 256 signs (`font/glyph_E2.png`, for `U+E200` to `U+E2FF`). So each such picture gets a place
//! on one of those pages, and wherever a text goes to a Bedrock player its characters are swapped for what is there
//! (`text::for_reader`).
//!
//! Measured in the real game (`pictures::bedrock` rests on it too): a pixel of a page is as large as one of the game's own letters,
//! which are 8 high, however large the page is, and a sign ends at the last of its columns that has something in it. Others who bring
//! packs to it say that it stands on the line with the bottom of its place. So a picture is brought to as many pixels as it is high
//! on Java. What is too large for a line (the backgrounds of menus, which packs draw this way) is left out there.

use super::item_looks::shape::{Files, full};
use super::pack_files::Extra;
use crate::skin::image::Image;
use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The font of all texts that name none.
const DEFAULT: &str = "minecraft:default";
/// Bedrock's pages for signs that no language has. The two before them are the game's own, with buttons and the like, and those in
/// between hold the colours of plugins' pictures (`pictures::bedrock`).
const PAGES: [std::ops::RangeInclusive<u32>; 2] = [0xe2..=0xe7, 0xf0..=0xf8];
/// The largest sign, and how much higher than its line it may begin.
const HIGHEST: u32 = 32;
const WIDEST: u32 = 64;
const MOST_ABOVE: u32 = 8;
/// So many pages there may be of places 16, 32 and 64 wide. (The largest take 4 MB of a device's memory each.)
const MOST_PAGES: [(u32, usize); 3] = [(16, 15), (32, 6), (64, 2)];
/// A font with more pictures is no set of signs but what somebody paints with, dot by dot.
const MOST_IN_A_FONT: usize = 1024;
/// The characters that gaps are written as until the text is whole: `GAP` is one of `-MOST_GAP` pixels.
const GAP: u32 = 0xf_0000;
const MOST_GAP: i32 = 0x800;
/// How wide a space is.
const SPACE: i32 = 4;
/// Fonts that name others are followed so far.
const DEEPEST: usize = 8;
/// How high Java draws a picture that a text names, and a letter.
const LINE: u32 = 8;

/// What a character of a pack's font is to Bedrock's players.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sign {
    /// It is on a page of theirs under this one.
    Drawn(char),
    /// Nothing is seen of it, but what comes next moves by so many pixels.
    Gap(i32),
}

/// What a pack's font says of a character.
enum Glyph {
    /// A letter like the game's own, only in another hand.
    Letter,
    Gap(i32),
    /// What is seen of it, in pixels of the screen, and how far it moves what comes next.
    Picture(Image, i32),
}

#[derive(Default, PartialEq)]
pub struct Fonts {
    fonts: HashMap<String, HashMap<char, Sign>>,
    /// Those that texts name, by the atlas and the name in it.
    pictures: HashMap<(String, String), char>,
}

/// Makes a picture smaller, each pixel the mean of those it stands for, or larger by whole pixels.
pub(super) fn sized(of: &Image, w: u32, h: u32) -> Image {
    if w >= of.w && h >= of.h {
        return of.scaled(w, h);
    }
    let mut out = Image::new(w, h);
    // How much of each pixel in a row (or column) falls into the `i`th of `n` parts.
    let parts = |i: u32, n: u32, all: u32| {
        let (from, to) = (i as f32 * all as f32 / n as f32, (i + 1) as f32 * all as f32 / n as f32);
        (from as u32..(to.ceil() as u32).min(all)).map(move |p| (p, (to.min(p as f32 + 1.0) - from.max(p as f32)).max(0.0)))
    };
    for y in 0..h {
        for x in 0..w {
            let (mut sum, mut room) = ([0.0f32; 4], 0.0);
            for (py, high) in parts(y, h, of.h) {
                for (px, wide) in parts(x, w, of.w) {
                    let [r, g, b, a] = of.get(px, py).map(f32::from);
                    let part = high * wide;
                    room += part;
                    sum = [sum[0] + r * a * part, sum[1] + g * a * part, sum[2] + b * a * part, sum[3] + a * part];
                }
            }
            if sum[3] > 0.0 {
                let of = |v: f32| (v / sum[3]).round().clamp(0.0, 255.0) as u8;
                out.set(x, y, [of(sum[0]), of(sum[1]), of(sum[2]), (sum[3] / room).round().clamp(0.0, 255.0) as u8]);
            }
        }
    }
    out
}

/// A page of signs in places of `side` pixels, each at the left and the bottom of its own.
pub(super) fn page<'a>(side: u32, signs: impl IntoIterator<Item = (u32, &'a Image)>) -> Vec<u8> {
    let mut page = Image::new(side * 16, side * 16);
    for (at, sign) in signs {
        let (w, h) = (sign.w.min(side), sign.h.min(side));
        page.blit(sign, [0, 0, w, h], [at % 16 * side, at / 16 * side + side - h, w, h], false);
    }
    page.encode_png()
}

/// A plugin's icon as Java has it in a text, as high as a letter.
pub(super) fn icon(png: &[u8]) -> Option<Image> {
    let icon = Image::decode_png(png).ok()?;
    Some(sized(&icon, (icon.w * LINE / icon.h).clamp(1, 2 * LINE), LINE))
}

/// How a picture in a font is drawn there: `height` pixels high, `ascent` of them above the line. (`BitmapProvider`)
fn drawn(cell: &Image, height: i32, ascent: i32) -> Glyph {
    let seen = |x: u32, y: u32| cell.get(x, y)[3] > 0;
    let wide = (0..cell.w).rev().find(|&x| (0..cell.h).any(|y| seen(x, y))).map_or(0, |x| x + 1);
    let scale = height as f32 / cell.h as f32;
    let step = (0.5 + wide as f32 * scale) as i32 + 1;
    let rows: Vec<u32> = (0..cell.h).filter(|&y| (0..wide).any(|x| seen(x, y))).collect();
    let (Some(&top), Some(&bottom)) = (rows.first(), rows.last()) else { return Glyph::Gap(step) };
    let of = |pixels: u32| (pixels as f32 * scale).round() as i32;
    let (w, h) = (of(wide).max(1) as u32, of(bottom + 1 - top).max(1) as u32);
    if height <= 0 || h > HIGHEST || w > WIDEST {
        return Glyph::Gap(step);
    }
    let mut part = Image::new(wide, bottom + 1 - top);
    part.blit(cell, [0, top, wide, part.h], [0, 0, wide, bottom + 1 - top], false);
    // (The last row of a letter's place is below the line.)
    let above = (of(cell.h - 1 - bottom) - (height - ascent) + 1).clamp(0, MOST_ABOVE as i32) as u32;
    let mut out = Image::new(w, h + above);
    out.blit(&sized(&part, w, h), [0, 0, w, h], [0, 0, w, h], false);
    Glyph::Picture(out, step)
}

/// Whether a picture with these characters is an alphabet: they are letters there too, and not signs under a letter's name.
fn is_alphabet(rows: &[Vec<char>]) -> bool {
    let all: BTreeSet<char> = rows.iter().flatten().copied().collect();
    let of = |range: std::ops::RangeInclusive<char>| all.range(range).count();
    of('a'..='z').max(of('A'..='Z')) >= 24 || of('0'..='9') == 10
}

fn is_private(c: char) -> bool {
    ('\u{e000}'..='\u{f8ff}').contains(&c)
}

struct Reader<'a> {
    files: &'a Files<'a>,
    /// So many pictures the font has.
    many: usize,
    sheets: HashMap<String, Option<Image>>,
}

impl Reader<'_> {
    /// Adds what a font says of characters that `out` does not have yet: the first word counts.
    fn font(&mut self, id: &str, deep: usize, out: &mut BTreeMap<char, Glyph>) {
        let Some((ns, name)) = id.split_once(':') else { return };
        let Some(font) = self.files.packs.get(&format!("assets/{ns}/font/{name}.json")) else { return };
        let Ok(font) = serde_json::from_slice::<Json>(font) else { return };
        for one in font["providers"].as_array().into_iter().flatten() {
            // (Those are for players who asked for the plainer font.)
            if one["filter"]["uniform"] == true {
                continue;
            }
            match one["type"].as_str().map(|t| t.trim_start_matches("minecraft:")) {
                Some("reference") if deep < DEEPEST => {
                    if let Some(other) = one["id"].as_str() {
                        self.font(&full(other), deep + 1, out);
                    }
                }
                Some("space") => {
                    for (key, step) in one["advances"].as_object().into_iter().flatten() {
                        if let (Some(c), Some(step)) = (key.chars().next(), step.as_f64()) {
                            out.entry(c).or_insert(if c == ' ' { Glyph::Letter } else { Glyph::Gap(step.round() as i32) });
                        }
                    }
                }
                Some("bitmap") => self.bitmap(one, out),
                _ => {}
            }
        }
    }

    fn bitmap(&mut self, one: &Json, out: &mut BTreeMap<char, Glyph>) {
        let rows: Vec<Vec<char>> = one["chars"].as_array().into_iter().flatten().filter_map(|r| Some(r.as_str()?.chars().collect())).collect();
        let columns = rows.first().map_or(0, Vec::len);
        if columns == 0 || rows.iter().any(|r| r.len() != columns) {
            return;
        }
        let alphabet = is_alphabet(&rows);
        let (height, ascent) = (one["height"].as_i64().unwrap_or(LINE.into()), one["ascent"].as_i64().unwrap_or(0));
        let (height, ascent) = (height.clamp(-256, 256) as i32, ascent.clamp(-1024, 256) as i32);
        for (y, x, c) in rows.iter().enumerate().flat_map(|(y, row)| row.iter().enumerate().map(move |(x, c)| (y as u32, x as u32, *c))) {
            if c == '\0' || out.contains_key(&c) {
                continue;
            }
            if c == ' ' || (alphabet && !is_private(c)) {
                out.insert(c, Glyph::Letter);
                continue;
            }
            self.many += 1;
            if self.many > MOST_IN_A_FONT {
                out.insert(c, Glyph::Gap(0));
                continue;
            }
            let Some(file) = one["file"].as_str().map(|f| full(f.trim_end_matches(".png"))) else { return };
            let files = self.files;
            let Some(sheet) = self.sheets.entry(file.clone()).or_insert_with(|| files.picture(&file)) else { return };
            let (w, h) = (sheet.w / columns as u32, sheet.h / rows.len() as u32);
            if w == 0 || h == 0 {
                return;
            }
            let mut cell = Image::new(w, h);
            cell.blit(sheet, [x * w, y * h, w, h], [0, 0, w, h], false);
            out.insert(c, drawn(&cell, height, ascent));
        }
    }
}

/// The pages as they fill.
struct Pages {
    free: Vec<u32>,
    /// By number: the side of a place, and what is in which.
    filled: BTreeMap<u32, (u32, BTreeMap<u32, Image>)>,
    known: HashMap<Image, char>,
    left_out: usize,
}

fn place(sign: &Image) -> u32 {
    sign.w.max(sign.h).clamp(16, 64).next_power_of_two()
}

impl Pages {
    /// The character for a picture. Each is there once.
    fn add(&mut self, sign: Image) -> Option<char> {
        if let Some(c) = self.known.get(&sign) {
            return Some(*c);
        }
        let side = place(&sign);
        let most = MOST_PAGES.iter().find(|(s, _)| *s == side).map_or(0, |(_, most)| *most);
        let of_that_side: Vec<u32> = self.filled.iter().filter(|(_, (s, _))| *s == side).map(|(page, _)| *page).collect();
        let next = |filled: &BTreeMap<u32, Image>| (0..256).find(|at| !filled.contains_key(at));
        let found = of_that_side.iter().find_map(|page| Some((*page, next(&self.filled[page].1)?)));
        let (page, at) = match found {
            Some(found) => found,
            None if of_that_side.len() < most && !self.free.is_empty() => (self.free.remove(0), 0),
            None => {
                self.left_out += 1;
                return None;
            }
        };
        let c = char::from_u32(page << 8 | at)?;
        self.filled.entry(page).or_insert_with(|| (side, BTreeMap::new())).1.insert(at, sign.clone());
        self.known.insert(sign, c);
        Some(c)
    }
}

/// Whether a file of Java's pack is a font, by its path.
fn font_of(path: &str) -> Option<String> {
    let (ns, rest) = path.strip_prefix("assets/")?.split_once('/')?;
    Some(format!("{ns}:{}", rest.strip_prefix("font/")?.strip_suffix(".json")?))
}

/// The file behind a picture that a text names, by the folder that its atlas is made of.
fn file_of(atlas: &str, sprite: &str) -> String {
    let (ns, name) = sprite.split_once(':').unwrap_or(("minecraft", sprite));
    let folder = match atlas {
        "gui" if name.starts_with("mob_effect/") => "",
        "gui" => "gui/sprites/",
        "particles" => "particle/",
        "paintings" => "painting/",
        "map_decorations" => "map/decorations/",
        _ => "",
    };
    format!("{ns}:{folder}{name}")
}

/// An atlas and a name in it as they are compared.
fn named(atlas: Option<&str>, sprite: &str) -> (String, String) {
    (atlas.map_or("blocks", |a| a.trim_start_matches("minecraft:")).to_string(), full(sprite))
}

/// The signs of all packs' fonts, and the pictures that texts name (`given::pictures`), if any; their pages go into Bedrock's pack.
/// `icons`: so many characters from `content::FIRST_ICON` on are taken.
pub fn make(
    packs: &mut Extra,
    icons: std::ops::Range<u32>,
    wanted: &BTreeSet<(Option<String>, String)>,
    games: &(dyn Fn(&str) -> Option<Vec<u8>> + Sync),
) -> Option<Fonts> {
    let ids: Vec<String> = packs.java.keys().filter_map(|path| font_of(path)).collect();
    if ids.is_empty() && wanted.is_empty() {
        return None;
    }
    let files = Files::of(&packs.java, games);
    // Pages that packs for Bedrock bring themselves stay as they are.
    let theirs: HashSet<u32> = packs
        .bedrock
        .keys()
        .filter_map(|path| u32::from_str_radix(path.to_ascii_lowercase().strip_prefix("font/glyph_")?.strip_suffix(".png")?, 16).ok())
        .collect();
    let for_icons = icons.start >> 8..icons.end.div_ceil(256);
    let free = PAGES.into_iter().flatten().filter(|page| !theirs.contains(page) && (icons.is_empty() || !for_icons.contains(page))).collect();
    let mut pages = Pages { free, filled: BTreeMap::new(), known: HashMap::new(), left_out: 0 };
    let mut reader = Reader { files: &files, many: 0, sheets: HashMap::new() };
    let mut fonts = Fonts::default();
    let mut read: Vec<(String, BTreeMap<char, Glyph>)> = Vec::new();
    for id in ids {
        let mut font = BTreeMap::new();
        reader.many = 0;
        reader.font(&id, 0, &mut font);
        if reader.many > MOST_IN_A_FONT {
            log::warn!(
                "the font {id} of a resource pack has {} pictures: Bedrock players do not see them, for whom only {MOST_IN_A_FONT} would count",
                reader.many
            );
            font.values_mut().filter(|g| matches!(g, Glyph::Picture(..))).for_each(|g| *g = Glyph::Gap(0));
        }
        read.push((id, font));
    }
    // A sign in all texts keeps its number where it can: names in other files may have it.
    if let Some((_, font)) = read.iter().find(|(id, _)| id == DEFAULT) {
        for (c, glyph) in font {
            let (page, at) = (*c as u32 >> 8, *c as u32 & 0xff);
            if let Glyph::Picture(sign, _) = glyph
                && is_private(*c)
                && (pages.filled.contains_key(&page) || pages.free.contains(&page))
            {
                pages.free.retain(|p| *p != page);
                let (side, filled) = pages.filled.entry(page).or_insert_with(|| (16, BTreeMap::new()));
                *side = place(sign).max(*side);
                filled.insert(at, sign.clone());
                pages.known.entry(sign.clone()).or_insert(*c);
            }
        }
    }
    for (id, font) in read {
        let mut signs = HashMap::new();
        for (c, glyph) in font {
            let (page, at) = (c as u32 >> 8, c as u32 & 0xff);
            let is_there = id == DEFAULT && is_private(c) && (theirs.contains(&page) || pages.filled.get(&page).is_some_and(|(_, f)| f.contains_key(&at)));
            let sign = match glyph {
                Glyph::Letter => continue,
                Glyph::Picture(..) if is_there => continue,
                Glyph::Gap(step) => Sign::Gap(step),
                Glyph::Picture(sign, step) => pages.add(sign).map_or(Sign::Gap(step), Sign::Drawn),
            };
            signs.insert(c, sign);
        }
        if !signs.is_empty() {
            fonts.fonts.insert(id, signs);
        }
    }
    for (atlas, sprite) in wanted {
        let key = named(atlas.as_deref(), sprite);
        if let Some(sign) = files.picture(&file_of(&key.0, &key.1))
            && let Some(c) = pages.add(sized(&sign, (sign.w * LINE / sign.h.max(1)).clamp(1, WIDEST), LINE))
        {
            fonts.pictures.insert(key, c);
        }
    }
    if pages.left_out > 0 {
        log::warn!("{} signs of the resource packs' fonts are left out for Bedrock players, whose game has no more room for them", pages.left_out);
    }
    for (number, (side, signs)) in pages.filled {
        packs.bedrock.insert(format!("font/glyph_{number:02X}.png"), page(side, signs.iter().map(|(at, sign)| (*at, sign))));
    }
    Some(fonts)
}

impl Fonts {
    /// Adds a text in this font to `out`, with what stands for its characters. The gaps in it wait for `settle`.
    pub fn write(&self, text: &str, font: Option<&str>, out: &mut String) {
        let signs = match font {
            None => self.fonts.get(DEFAULT),
            Some(font) if font.contains(':') => self.fonts.get(font),
            Some(font) => self.fonts.get(&full(font)),
        };
        let Some(signs) = signs else { return out.push_str(text) };
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            match signs.get(&c) {
                // (A code for a colour is no letter.)
                None if c == '§' => out.extend([c].into_iter().chain(chars.next())),
                None => out.push(c),
                Some(Sign::Drawn(sign)) => out.push(*sign),
                Some(Sign::Gap(step)) => out.extend(char::from_u32(GAP + (step.clamp(&-MOST_GAP, &(MOST_GAP - 1)) + MOST_GAP) as u32)),
            }
        }
    }

    /// The character for a picture that a text names.
    pub fn picture(&self, atlas: Option<&str>, sprite: &str) -> Option<char> {
        if self.pictures.is_empty() {
            return None;
        }
        self.pictures.get(&named(atlas, sprite)).copied()
    }
}

/// Puts spaces where the gaps in a whole text come to something. Bedrock's game cannot go back in a line.
pub fn settle(text: &mut String) {
    let gap = |c: char| (c as u32).checked_sub(GAP).filter(|g| *g < 2 * MOST_GAP as u32).map(|g| g as i32 - MOST_GAP);
    if !text.chars().any(|c| gap(c).is_some()) {
        return;
    }
    let mut out = String::with_capacity(text.len());
    let mut owed = 0;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if let Some(step) = gap(c) {
            owed += step;
        } else if c == '§' {
            out.extend([c].into_iter().chain(chars.next()));
        } else {
            out.extend(std::iter::repeat_n(' ', ((owed + SPACE / 2) / SPACE).clamp(0, 40) as usize));
            owed = 0;
            out.push(c);
        }
    }
    *text = out;
}

#[cfg(test)]
mod tests;
