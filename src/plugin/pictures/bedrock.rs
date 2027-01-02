//! Pictures plugins put on a player's screen, for Bedrock clients.
//!
//! Bedrock's screens are drawn from files a pack may add to, and what a server can put in
//! them is text. So, much as for Java, a picture is text in characters of the pack's own.
//! There is no colour to give a character (text has the 16 of chat), so each colour has one:
//! `font/glyph_E8.png` to `glyph_EF.png` hold a pixel of each of 2028 colours, and a
//! picture's are shown as the nearest. The text goes as a title, the one text of any
//! length, with a mark in front. `ui/hud_screen.json` of the pack keeps marked titles from
//! showing as titles, and draws the title of the moment in its corner. It keeps none of them:
//! on real devices what was kept did not show later, and a screen that opened while a picture was
//! the title kept that one in every corner. What lies over the hearts and the hunger bar goes as
//! the subtitle: a client has one title at a time, so as titles these took a map off the screen.
//! A real title would too, so beside a picture its words go as the subtitle as well, and the
//! pack draws them. Words that do not fit there have the title for themselves: `Titles` then
//! sees to it that a picture does not cut them short.
//!
//! It is a pack apart from the one with what plugins add: both that one (a plugin's own
//! files) and the look's may have a `ui/hud_screen.json`, and the game puts those of
//! several packs together.
//!
//! What is known of the client's text (measured on 1.26.70 by the wujie-minimap project):
//! labels bound to the title of the moment show it for as long as it stays, and stop at its
//! end, so a picture is said again before that. A line is 10 units high, a character as wide as what is painted in its cell, and one unit
//! stands between characters. A pixel painted 9 wide and 10 high is then 10 by 10. A clear
//! column before what is painted does not count for the width either: with only a dot in the ninth,
//! a clear pixel was 2 units wide on an Xbox and not 10 (measured in a photo, 2026-12-31).

use super::super::content::BedrockPack;
use super::super::{FullPicture, ScreenCorner, ScreenPicture};
use super::solid;
use crate::game::command_out::TitleKind;
use crate::skin::image::Image;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

/// The first of the characters: U+E800, clear of the game's own (U+E000 to U+E1FF) and of
/// plugins' icons (U+E300 to U+E6FF).
const FIRST: u32 = 0xE800;
const PAGES: u32 = 8;
/// How many shades of red, green and blue there are: close to equal, so that greys stay grey.
const SHADES: [u32; 3] = [13, 13, 12];
/// The character for a pixel that is seen through.
const CLEAR: u32 = PAGES * 256 - 1;
/// How far from the side (either way from the middle for `Top`) a picture may start: the way
/// there is filled with clear pixels.
const AWAY: i32 = 96;

/// How much there is, of 255, of the line that makes a clear character as wide as the others.
const DOT: u8 = 26;

/// The marks, by corner: left, middle and right, then that of what lies over the hearts and the
/// hunger bar. As in the pack's `ui/hud_screen.json`.
const MARKS: [&str; 4] = ["flint_pic_l_", "flint_pic_m_", "flint_pic_r_", "flint_pic_b_"];
const BARS: usize = 3;

/// The mark of a subtitle that begins with a real title's words: a row with its name and one with
/// the line below it, then the rows over the bars, if there are any.
const WORDS_MARK: &str = "flint_pic_t_";
/// How many characters of a name and of the line below it surely fit side by side on a screen.
const WORDS_ROOM: [usize; 2] = [32, 64];

/// The mark of the picture that fills the screen, and its place behind the corners.
const FULL_MARK: &str = "flint_pic_f_";
const FULL: usize = MARKS.len();

/// The least time between two pictures: the client takes one over in a few frames.
const APART: Duration = Duration::from_millis(150);
/// Fade in, stay and fade out of a picture's title, in ticks: it is there at once.
pub const PICTURE_TIMES: [i32; 3] = [0, 100, 0];
/// A picture is said again after this long: before its title ends, and because a screen the
/// client has set up anew has none.
const AGAIN: Duration = Duration::from_secs(3);

/// The pack that draws pictures, the same for every server.
pub fn pack() -> &'static BedrockPack {
    static PACK: LazyLock<BedrockPack> = LazyLock::new(|| {
        // (Without its comments, which stand on lines of their own.)
        let hud = include_str!("../../assets/pictures_on_bedrock/hud_screen.json");
        let hud: String = hud.lines().filter(|l| !l.trim_start().starts_with("//")).map(|l| format!("{l}\n")).collect();
        let mut files = vec![("ui/hud_screen.json".to_string(), hud.into_bytes())];
        for page in 0..PAGES {
            files.push((format!("font/glyph_{:02X}.png", (FIRST >> 8) + page), sheet(page)));
        }
        BedrockPack::seal("Flint pictures", "Draws what this server's plugins show on the screen, a map for one", &files)
    });
    &PACK
}

/// The number of the shown colour nearest to one.
fn nearest(rgb: u32) -> u32 {
    let step = |shift: u32, n: u32| ((rgb >> shift & 0xff) * (n - 1) * 2 + 255) / 510;
    (step(16, SHADES[0]) * SHADES[1] + step(8, SHADES[1])) * SHADES[2] + step(0, SHADES[2])
}

/// The colour with a number, if there is one.
fn color(n: u32) -> Option<[u8; 3]> {
    let part = |v: u32, n: u32| ((v * 255 * 2 + n - 1) / ((n - 1) * 2)) as u8;
    let [r, g, b] = [n / SHADES[2] / SHADES[1], n / SHADES[2] % SHADES[1], n % SHADES[2]];
    (r < SHADES[0]).then(|| [part(r, SHADES[0]), part(g, SHADES[1]), part(b, SHADES[2])])
}

/// 256 characters, in 16 rows of 16 cells of 16 by 16.
fn sheet(page: u32) -> Vec<u8> {
    let mut img = Image::new(256, 256);
    for k in 0..256 {
        let n = page * 256 + k;
        let (left, top) = (k % 16 * 16, k / 16 * 16);
        if let Some([r, g, b]) = color(n) {
            for (x, y) in (0..10).flat_map(|y| (0..9).map(move |x| (x, y))) {
                img.set(left + x, top + y, [r, g, b, 255]);
            }
        } else if n == CLEAR {
            // As wide as the others, by a line (a tenth of a pixel high) nobody sees.
            (0..9).for_each(|x| img.set(left + x, top, [0, 0, 0, DOT]));
        }
    }
    img.encode_png()
}

fn corner(p: &ScreenPicture) -> usize {
    match p.corner {
        ScreenCorner::TopLeft => 0,
        ScreenCorner::Top => 1,
        ScreenCorner::TopRight => 2,
        ScreenCorner::Hearts | ScreenCorner::HungerBar | ScreenCorner::BesideHotbar => BARS,
    }
}

/// The rows of characters that draw the (checked) pictures of one corner, a later one over
/// the ones before.
fn rows(at: usize, pictures: &[&ScreenPicture]) -> String {
    // Where each begins, from the text's left: as far from its right as it is from the
    // screen's on that side, and the same room on both sides of the middle.
    let side = |p: &ScreenPicture| (p.x.clamp(0, AWAY), p.width as i32);
    let middle = |p: &ScreenPicture| p.x.clamp(-AWAY, AWAY) - p.width as i32 / 2;
    let half = pictures.iter().map(|p| (-middle(p)).max(middle(p) + p.width as i32)).max().unwrap_or(0);
    let wide = pictures.iter().map(|p| side(p).0 + side(p).1).max().unwrap_or(0);
    // (At the lower edge it is as wide as the place: the hunger bar's is put down by its right end.)
    let w = match at {
        1 => half * 2,
        3.. => pictures.first().and_then(|p| super::room(p.corner)).map_or(0, |[w, _]| w as i32),
        _ => wide,
    } as usize;
    let h = pictures.iter().map(|p| p.y as usize + p.height as usize).max().unwrap_or(0);
    let mut cells = vec![CLEAR; w * h];
    for p in pictures {
        let left = match at {
            0 | 3.. => side(p).0,
            1 => half + middle(p),
            _ => wide - side(p).0 - side(p).1,
        } as usize;
        for (i, c) in p.pixels.iter().enumerate().filter(|(_, c)| solid(**c)) {
            let (x, y) = (i % p.width as usize, i / p.width as usize);
            cells[(p.y as usize + y) * w + left + x] = nearest(*c);
        }
    }
    let mut out = String::with_capacity(w * h * 3 + h);
    for (y, row) in cells.chunks(w.max(1)).enumerate() {
        if y > 0 {
            out.push('\n');
        }
        // (An empty line is as high as any.)
        if row.iter().any(|c| *c != CLEAR) {
            out.extend(row.iter().filter_map(|c| char::from_u32(FIRST + c)));
        }
    }
    out
}

/// The rows over the hearts, below them those over the hunger bar, and then those beside the hotbar, if
/// there is anything: each label shows its part.
fn bars(pictures: &[&ScreenPicture]) -> String {
    let mut out = String::new();
    for bar in [ScreenCorner::Hearts, ScreenCorner::HungerBar, ScreenCorner::BesideHotbar] {
        let here: Vec<&ScreenPicture> = pictures.iter().filter(|p| p.corner as u8 == bar as u8).copied().collect();
        if here.is_empty() && matches!(bar, ScreenCorner::BesideHotbar) {
            break;
        }
        let text = rows(BARS, &here);
        let mut lines = text.split('\n');
        for _ in 0..super::room(bar).map_or(0, |[_, h]| h) {
            if !out.is_empty() {
                out.push('\n');
            }
            match lines.next().unwrap_or("") {
                // (Never empty: the second half stands where it does by the lines above it.)
                "" => out.extend(char::from_u32(FIRST + CLEAR)),
                line => out.push_str(line),
            }
        }
    }
    out
}

/// Can the pack draw this in one row of so many characters?
fn fits(text: &str, room: usize) -> bool {
    let (mut wide, mut chars) = (0, text.chars());
    while let Some(c) = chars.next() {
        match c {
            '\n' => return false,
            // A colour, which has no width.
            '§' => _ = chars.next(),
            // (Letters of other scripts may be twice as wide.)
            _ => wide += 1 + usize::from(c >= '\u{1100}'),
        }
    }
    wide <= room
}

/// A real title whose words stand beside pictures, until its time is over.
struct Words {
    name: String,
    line: String,
    until: Instant,
}

/// What to do with a real title, subtitle or text above the hotbar.
#[derive(Debug, Default, PartialEq)]
pub struct Before {
    /// The times to send first, if the client has others.
    pub times: Option<[i32; 3]>,
    /// The subtitle to send first, in place of what the client has.
    pub subtitle: Option<String>,
    /// It is not to be sent itself: it goes with the pictures, or with the title to come.
    pub kept: bool,
}

/// What a client's titles are busy with: which pictures it still has to be sent, and when it
/// may be sent one.
pub struct Titles {
    /// The client has the pack.
    pub on: bool,
    /// The last is the picture that fills the screen, the one before it what lies over the bars.
    corners: [Corner; MARKS.len() + 1],
    /// The rows over the bars. Their corner's text is the whole subtitle: these and `words`.
    bars: String,
    words: Option<Words>,
    /// The real subtitle for the next real title, and whether the client has yet to be sent it.
    line: String,
    line_kept: bool,
    /// The client's subtitle is, or may be, one of ours.
    under: bool,
    /// Until when a real title shows.
    busy: Option<Instant>,
    /// The line has no room for a picture before then.
    held: Option<Instant>,
    /// When the last picture went.
    sent: Option<Instant>,
    /// Fade in, stay and fade out of real titles, in ticks.
    times: [i32; 3],
    /// Whether the client has a picture's times in place of those, if that is known.
    for_pictures: Option<bool>,
}

#[derive(Default, Clone)]
struct Corner {
    text: String,
    /// When it has to go to the client (again).
    due: Option<Instant>,
}

/// The game's own times of a title.
const TIMES: [i32; 3] = [10, 70, 20];

impl Default for Titles {
    fn default() -> Titles {
        Titles { on: false, corners: Default::default(), bars: String::new(), words: None, line: String::new(), line_kept: false, under: false, busy: None, held: None, sent: None, times: TIMES, for_pictures: Some(false) }
    }
}

impl Titles {
    /// The player's pictures are these now.
    pub fn show(&mut self, pictures: &[ScreenPicture], now: Instant) {
        if !self.on {
            return;
        }
        for (at, c) in self.corners[..FULL].iter_mut().enumerate() {
            let here: Vec<&ScreenPicture> = pictures.iter().filter(|p| corner(p) == at).collect();
            let text = match at {
                _ if here.is_empty() => String::new(),
                BARS => bars(&here),
                _ => rows(at, &here),
            };
            if at == BARS {
                self.bars = text;
            } else if text != c.text {
                *c = Corner { text, due: Some(now) };
            }
        }
        self.subtitle(now);
    }

    /// Put our subtitle together again: a title's words, and what lies over the bars.
    fn subtitle(&mut self, now: Instant) {
        let text = match &self.words {
            // (The colours of a row would go on in the next.)
            Some(w) if self.bars.is_empty() => format!("{WORDS_MARK}{}\n§r{}", w.name, w.line),
            Some(w) => format!("{WORDS_MARK}{}\n§r{}\n§r{}", w.name, w.line, self.bars),
            None if self.bars.is_empty() => String::new(),
            None => format!("{}{}", MARKS[BARS], self.bars),
        };
        if text != self.corners[BARS].text {
            self.corners[BARS] = Corner { text, due: Some(now) };
        }
    }

    /// How long a real title is there.
    fn lasting(&self) -> Duration {
        let ticks: i64 = self.times.iter().map(|t| i64::from((*t).max(0))).sum();
        // (No title is longer than an hour here.)
        Duration::from_millis((ticks * 50).clamp(0, 3_600_000) as u64)
    }

    /// This picture fills the screen now, over all others, or none does.
    pub fn show_full(&mut self, picture: Option<&FullPicture>, now: Instant) {
        if !self.on {
            return;
        }
        let text = picture.map_or_else(String::new, |p| {
            let mut out = String::with_capacity(p.pixels.len() * 3 + p.height as usize);
            for (y, row) in p.pixels.chunks(p.width.max(1) as usize).enumerate() {
                if y > 0 {
                    out.push('\n');
                }
                out.extend(row.iter().filter_map(|c| char::from_u32(FIRST + nearest(*c))));
            }
            out
        });
        let c = &mut self.corners[FULL];
        if text != c.text {
            let gone = text.is_empty();
            *c = Corner { text, due: Some(now) };
            if gone {
                // (After it, in their order.)
                self.again(now + APART);
            }
        }
    }

    /// The client carries on from another server process: whose times it has is not known.
    pub fn resumed(&mut self) {
        self.for_pictures = None;
        self.under = true;
    }

    /// Something else had the screen: every picture is said again as soon as there is room,
    /// and not only when it would have been.
    fn again(&mut self, now: Instant) {
        self.corners.iter_mut().filter(|c| !c.text.is_empty()).for_each(|c| c.due = Some(now));
    }

    /// A real title goes to the client, or the subtitle ahead of it. The times to send first,
    /// if the client has others.
    fn title(&mut self, now: Instant) -> Option<[i32; 3]> {
        // (A moment more, for the way there.)
        self.busy = Some(now + self.lasting() + Duration::from_millis(250));
        self.again(now);
        (self.for_pictures.replace(false) != Some(false)).then_some(self.times)
    }

    /// A real title, subtitle or text above the hotbar is to go to the client. (No `text`: it is
    /// one that only the client can read, of `/titleraw`.)
    pub fn before(&mut self, kind: &TitleKind, text: Option<&str>, now: Instant) -> Before {
        // (A picture that fills the screen makes room, and a title that has it stays there.)
        let pictures = self.corners[FULL].text.is_empty() && self.corners[..FULL].iter().any(|c| !c.text.is_empty());
        let beside = self.on && pictures && self.busy.is_none_or(|b| b <= now) && text.is_some();
        let text = text.unwrap_or_default();
        let kept = Before { kept: true, ..Default::default() };
        match kind {
            TitleKind::ActionBar => Before::default(),
            TitleKind::Subtitle => {
                self.line = text.to_string();
                self.line_kept = beside;
                if !beside {
                    self.words = None;
                    self.subtitle(now);
                    self.under = false;
                    return Before { times: self.title(now), ..Default::default() };
                }
                if let Some(w) = self.words.as_mut().filter(|_| fits(text, WORDS_ROOM[1])) {
                    w.line = text.to_string();
                    self.subtitle(now);
                }
                kept
            }
            TitleKind::Title => {
                let new = std::mem::take(&mut self.line_kept);
                let mut line = std::mem::take(&mut self.line);
                // (Like Java's, a title in place of another keeps the line below it.)
                if let Some(w) = self.words.take().filter(|w| !new && w.until > now) {
                    line = w.line;
                }
                if beside && !text.is_empty() && fits(text, WORDS_ROOM[0]) && fits(&line, WORDS_ROOM[1]) {
                    self.words = Some(Words { name: text.to_string(), line, until: now + self.lasting() });
                    self.subtitle(now);
                    return kept;
                }
                self.subtitle(now);
                let ours = std::mem::take(&mut self.under);
                Before { times: self.title(now), subtitle: (new || ours).then_some(line), kept: false }
            }
        }
    }

    /// A picture's title goes to the client. The same, for its times.
    pub fn picture(&mut self) -> Option<[i32; 3]> {
        (self.for_pictures.replace(true) != Some(true)).then_some(PICTURE_TIMES)
    }

    /// The times of the titles to come (-1: left as it is), all of them known.
    pub fn times(&mut self, times: [i32; 3]) -> [i32; 3] {
        for (old, new) in self.times.iter_mut().zip(times) {
            if new >= 0 {
                *old = new;
            }
        }
        self.for_pictures = Some(false);
        self.times
    }

    /// The title on the screen is taken off it, whichever it is.
    pub fn clear(&mut self, reset: bool, now: Instant) {
        self.busy = None;
        self.words = None;
        self.line = String::new();
        self.line_kept = false;
        self.subtitle(now);
        self.again(now);
        if reset {
            self.times = TIMES;
            self.for_pictures = Some(false);
        }
    }

    /// Whose turn it is: the one that has waited longest. What fills the screen is alone.
    fn turn(&self) -> Option<(usize, &Corner)> {
        let full = !self.corners[FULL].text.is_empty();
        self.corners.iter().enumerate().filter(|(at, c)| c.due.is_some() && (!full || *at == FULL)).min_by_key(|(_, c)| c.due)
    }

    /// When the next picture may go, if one has to.
    pub fn deadline(&self) -> Option<Instant> {
        let due = self.turn()?.1.due?;
        // (Words are taken off when their time is over.)
        let due = self.words.as_ref().map_or(due, |w| due.min(w.until));
        Some([self.busy, self.held, self.sent.map(|s| s + APART)].into_iter().flatten().fold(due, Instant::max))
    }

    /// The line has no room for the one that is due: it waits, and by then it may be another.
    pub fn hold(&mut self, until: Instant) {
        self.held = Some(until);
    }

    /// The subtitle, if it needs one, and the title to send now, if it is time for them.
    pub fn next(&mut self, now: Instant) -> Option<(Option<String>, String)> {
        if self.deadline()? > now {
            return None;
        }
        if self.words.take_if(|w| w.until <= now).is_some() {
            self.subtitle(now);
        }
        let mut at = self.turn()?.0;
        if at == BARS {
            // The title of a corner's picture has to stay: it goes again with them.
            let corner = self.corners[..BARS].iter().enumerate().filter(|(_, c)| c.due.is_some()).min_by_key(|(_, c)| c.due);
            at = corner.map_or(BARS, |(at, _)| at);
        }
        let c = &mut self.corners[at];
        c.due = (!c.text.is_empty()).then(|| now + AGAIN);
        let title = match at {
            BARS => MARKS[BARS].to_string(),
            _ => format!("{}{}", MARKS.get(at).unwrap_or(&FULL_MARK), c.text),
        };
        let bars = &mut self.corners[BARS];
        let subtitle = if at == FULL || bars.text.is_empty() {
            self.under.then(String::new)
        } else {
            Some(bars.text.clone())
        };
        if at != FULL {
            bars.due = (!bars.text.is_empty()).then(|| now + AGAIN);
        }
        self.under = subtitle.as_ref().is_some_and(|s| !s.is_empty());
        self.sent = Some(now);
        Some((subtitle, title))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::Value as Json;
    use std::collections::BTreeMap;

    /// Draw a title as the pack does: the corner's mark, and the pixels by place.
    pub fn draw(title: &str) -> (&str, BTreeMap<(usize, usize), u32>) {
        let mark = MARKS.iter().chain([&FULL_MARK]).find(|m| title.starts_with(**m)).expect("a mark");
        let mut out = BTreeMap::new();
        let rest = &title[mark.len()..];
        let mut widths = std::collections::BTreeSet::new();
        for (y, line) in rest.split('\n').enumerate() {
            if !line.is_empty() {
                widths.insert(line.chars().count());
            }
            for (x, ch) in line.chars().enumerate() {
                let n = ch as u32 - FIRST;
                if n != CLEAR {
                    let [r, g, b] = color(n).expect("a colour");
                    out.insert((x, y), u32::from_be_bytes([0, r, g, b]));
                }
            }
        }
        assert!(widths.len() <= 1, "rows are of one width");
        (mark, out)
    }

    /// The title to send, where no subtitle goes with it.
    fn said(t: &mut Titles, now: Instant) -> Option<String> {
        t.next(now).map(|(subtitle, title)| {
            assert_eq!(subtitle, None);
            title
        })
    }

    fn picture(corner: ScreenCorner, x: i32, y: u8, w: u8, rgb: u32) -> ScreenPicture {
        ScreenPicture { width: w, height: 1, pixels: vec![0xff00_0000 | rgb; w as usize], corner, x, y }
    }

    #[test]
    fn every_colour_has_a_near_one_and_greys_stay_grey() {
        for n in 0..CLEAR {
            if let Some([r, g, b]) = color(n) {
                assert_eq!(nearest(u32::from_be_bytes([0, r, g, b])), n);
            }
        }
        let mut rng = fastrand::Rng::with_seed(3);
        for _ in 0..2000 {
            let c = rng.u32(..1 << 24);
            let near = color(nearest(c)).unwrap();
            for (a, b) in c.to_be_bytes()[1..].iter().zip(near) {
                assert!(a.abs_diff(b) <= 12, "{c:06x} {near:?}");
            }
        }
        for v in 0..=255 {
            let [r, g, b] = color(nearest(v * 0x01_0101)).unwrap();
            assert!(r == g && g.abs_diff(b) <= 24, "{v} {r} {g} {b}");
        }
    }

    #[test]
    fn pictures_stand_where_they_were_put() {
        let t0 = Instant::now();
        let mut t = Titles { on: true, ..Default::default() };
        let mut holes = picture(ScreenCorner::TopRight, 3, 2, 4, 0xffffff);
        holes.pixels[1] = 0;
        t.show(&[holes, picture(ScreenCorner::TopRight, 0, 0, 1, 0xff0000), picture(ScreenCorner::Top, 2, 0, 2, 0)], t0);
        let title = said(&mut t, t0).unwrap();
        assert_eq!(draw(&title), (MARKS[1], BTreeMap::from([((4, 0), 0), ((5, 0), 0)])));
        assert_eq!(title.chars().filter(|c| *c as u32 >= FIRST).count(), 6, "3 pixels on either side of the middle");
        let title = said(&mut t, t0 + APART).unwrap();
        // 7 wide: a pixel at the very right, four that end 3 before it, one of them clear.
        let want = [((6, 0), 0xff0000), ((0, 2), 0xffffff), ((2, 2), 0xffffff), ((3, 2), 0xffffff)];
        assert_eq!(draw(&title), (MARKS[2], BTreeMap::from(want)));
    }

    #[test]
    fn a_full_picture_is_there_until_it_is_taken_away() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let p = FullPicture { width: 3, height: 2, scale: 2, pixels: vec![0, 0xff_ffff, 0, 0, 0, 0xff_ffff] };
        let mut t = Titles::default();
        t.show_full(Some(&p), t0);
        assert_eq!(t.deadline(), None, "a client without the pack is sent none");
        t.on = true;
        t.show_full(Some(&p), t0);
        let title = said(&mut t, t0).unwrap();
        let white = 0xff_ffff;
        assert_eq!(draw(&title), (FULL_MARK, BTreeMap::from([((0, 0), 0), ((1, 0), white), ((2, 0), 0), ((0, 1), 0), ((1, 1), 0), ((2, 1), white)])));
        t.show_full(Some(&p), ms(500));
        assert_eq!(said(&mut t, ms(500)), None, "the same is not sent again");
        assert!(said(&mut t, ms(3000)).is_some(), "but said again before its title ends");
        t.show(&[picture(ScreenCorner::TopLeft, 0, 0, 1, 0xff_0000)], ms(3500));
        assert_eq!(t.deadline(), Some(ms(6000)), "a corner's waits for the screen");
        t.show_full(None, ms(4000));
        assert_eq!(said(&mut t, ms(4000)).as_deref(), Some(FULL_MARK));
        assert!(said(&mut t, ms(4150)).unwrap().starts_with(MARKS[0]));
        t.show(&[], ms(4500));
        assert!(said(&mut t, ms(4500)).is_some());
        assert_eq!(t.deadline(), None);
        // While the line has no room they wait, and only the newest is sent then.
        t.show_full(Some(&p), ms(5000));
        t.hold(ms(5050));
        assert_eq!((said(&mut t, ms(5049)), t.deadline()), (None, Some(ms(5050))));
        t.show_full(Some(&FullPicture { pixels: vec![white; 6], ..p.clone() }), ms(5049));
        assert!(draw(&said(&mut t, ms(5050)).unwrap()).1.values().all(|c| *c == white));
    }

    #[test]
    fn pictures_wait_for_titles_and_for_each_other() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut t = Titles::default();
        let red = picture(ScreenCorner::TopLeft, 0, 0, 1, 0xff0000);
        t.show(&[red.clone()], t0);
        assert_eq!(t.deadline(), None, "a client without the pack is sent none");
        t.on = true;
        t.show(&[red.clone(), picture(ScreenCorner::TopRight, 0, 0, 1, 0)], t0);
        assert!(said(&mut t, t0).unwrap().starts_with(MARKS[0]));
        assert_eq!((said(&mut t, ms(100)), t.deadline()), (None, Some(ms(150))));
        assert!(said(&mut t, ms(150)).unwrap().starts_with(MARKS[2]));
        // The same is not sent again at once, but after a while.
        t.show(&[red.clone(), picture(ScreenCorner::TopRight, 0, 0, 1, 0)], ms(400));
        assert_eq!(said(&mut t, ms(2900)), None);
        assert!(said(&mut t, ms(3000)).unwrap().starts_with(MARKS[0]));
        assert!(said(&mut t, ms(3150)).unwrap().starts_with(MARKS[2]));
        // A real title has its time: 10 + 20 + 10 ticks here.
        assert_eq!((t.picture(), t.picture()), (Some(PICTURE_TIMES), None));
        assert_eq!(t.times([-1, 20, 10]), [10, 20, 10]);
        assert_eq!(t.title(ms(5200)), None, "it was just told them");
        t.show(&[], ms(5300));
        assert_eq!((said(&mut t, ms(7400)), t.deadline()), (None, Some(ms(7450))));
        assert_eq!(said(&mut t, ms(7450)).as_deref(), Some(MARKS[0]), "nothing is left there");
        t.picture();
        // Taken away early, it makes room.
        assert_eq!((t.title(ms(7460)), t.title(ms(7460))), (Some([10, 20, 10]), None));
        t.clear(true, ms(7470));
        assert_eq!(said(&mut t, ms(7600)).as_deref(), Some(MARKS[2]));
        assert_eq!((t.deadline(), t.times), (None, TIMES));
    }

    /// A map keeps its title, whatever is shown over the bars.
    #[test]
    fn what_is_over_the_bars_goes_below_the_title() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let mut t = Titles { on: true, ..Default::default() };
        let map = picture(ScreenCorner::TopRight, 0, 0, 1, 0xff0000);
        let [heart, food] = [picture(ScreenCorner::Hearts, 9, 2, 3, 0xffffff), picture(ScreenCorner::HungerBar, 80, 8, 1, 0)];
        t.show(&[map.clone()], t0);
        let red = t.next(t0).unwrap();
        assert_eq!((red.0.as_ref(), draw(&red.1).0), (None, MARKS[2]));
        t.show(&[map.clone(), heart.clone(), food.clone()], ms(200));
        let both = t.next(ms(200)).unwrap();
        assert_eq!(both.1, red.1, "the map stays the title");
        let want = [((9, 2), 0xffffff), ((10, 2), 0xffffff), ((11, 2), 0xffffff), ((80, 17), 0)];
        let below = both.0.unwrap();
        // (`draw` wants rows of one width: those with nothing in them have one clear character.)
        let clear = char::from_u32(FIRST + CLEAR).unwrap().to_string();
        assert_eq!(below[MARKS[BARS].len()..].split('\n').count(), 18);
        let full: Vec<&str> = below[MARKS[BARS].len()..].split('\n').map(|l| if l == clear { "" } else { l }).collect();
        assert_eq!(draw(&format!("{}{}", MARKS[BARS], full.join("\n"))), (MARKS[BARS], BTreeMap::from(want)));
        // What is beside the hotbar comes behind the two bars, which stay as they are.
        let sign = picture(ScreenCorner::BesideHotbar, 30, 15, 4, 0xffffff);
        let three = bars(&[&sign, &heart, &food]);
        assert!(three.starts_with(&below[MARKS[BARS].len()..]) && three.split('\n').count() == 18 + 16);
        let last = three.rsplit('\n').next().unwrap();
        assert_eq!(last.chars().map(|c| c.to_string() != clear).collect::<Vec<_>>(), [vec![false; 30], vec![true; 4]].concat());
        assert_eq!(t.deadline(), Some(ms(3200)), "both are said again together");
        assert_eq!(t.next(ms(3200)).unwrap(), (Some(below), red.1.clone()));
        assert_eq!(t.deadline(), Some(ms(6200)));
        // The bars alone, then nothing.
        t.show(&[heart.clone()], ms(3400));
        let (sub, title) = t.next(ms(3400)).unwrap();
        assert!(sub.unwrap().starts_with(MARKS[BARS]) && title == MARKS[2]);
        let (sub, title) = t.next(ms(6400)).unwrap();
        assert!(sub.unwrap().starts_with(MARKS[BARS]) && title == MARKS[BARS]);
        t.show(&[], ms(6600));
        assert_eq!(t.next(ms(6600)), Some((Some(String::new()), MARKS[BARS].into())));
        assert_eq!(t.deadline(), None);
        // A real title has none of it below, and what fills the screen neither.
        t.show(&[heart], ms(7000));
        assert!(t.next(ms(7000)).is_some());
        t.picture();
        assert_eq!(t.before(&TitleKind::ActionBar, None, ms(7010)), Before::default(), "that has a line of its own");
        assert_eq!(t.before(&TitleKind::Title, None, ms(7010)), Before { times: Some(TIMES), subtitle: Some(String::new()), kept: false });
        assert_eq!(t.before(&TitleKind::Title, None, ms(7020)), Before::default());
        t.clear(false, ms(7100));
        assert!(t.next(ms(7200)).unwrap().0.is_some());
        assert_eq!(t.before(&TitleKind::Subtitle, None, ms(7210)).subtitle, None, "a real one takes its place");
        t.clear(false, ms(7220));
        assert!(t.next(ms(7360)).unwrap().0.is_some());
        t.show_full(Some(&FullPicture { width: 1, height: 1, scale: 2, pixels: vec![0] }), ms(7510));
        assert_eq!(t.next(ms(7510)).unwrap().0.as_deref(), Some(""));
        t.show_full(None, ms(7660));
        assert_eq!(t.next(ms(7660)).unwrap(), (None, FULL_MARK.into()));
        assert!(t.next(ms(7810)).unwrap().0.unwrap().starts_with(MARKS[BARS]));
    }

    #[test]
    fn a_title_stands_beside_pictures() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let (title, line) = (TitleKind::Title, TitleKind::Subtitle);
        let kept = Before { kept: true, ..Default::default() };
        let mut t = Titles { on: true, ..Default::default() };
        assert!(!t.before(&title, Some("Plains"), t0).kept, "no picture: it is a title like any");
        t.clear(false, t0);
        let map = |rgb| picture(ScreenCorner::TopRight, 0, 0, 1, rgb);
        t.show(&[map(0)], t0);
        assert!(t.next(t0).is_some() && t.picture().is_some());
        // The map goes on, and is the title; the words are below it, for 2 seconds.
        t.times([10, 20, 10]);
        assert_eq!(t.before(&line, Some("New biome"), ms(1000)), kept);
        assert_eq!(t.before(&title, Some("§aPlains"), ms(1000)), kept);
        let words = Some("flint_pic_t_§aPlains\n§rNew biome".to_string());
        let (sub, first) = t.next(ms(1000)).unwrap();
        assert!(sub == words && first.starts_with(MARKS[2]) && t.picture().is_some());
        t.show(&[map(0xff0000)], ms(1500));
        let (sub, second) = t.next(ms(1500)).unwrap();
        assert!(sub == words && second != first);
        // What lies over the bars comes after them, and stays when they go.
        t.show(&[map(0xff0000), picture(ScreenCorner::Hearts, 9, 2, 3, 0xffffff)], ms(2000));
        let sub = t.next(ms(2000)).unwrap().0.unwrap();
        assert!(sub.starts_with("flint_pic_t_§aPlains\n§rNew biome\n§r") && sub.split('\n').count() == 2 + 18);
        assert_eq!((t.next(ms(2999)), t.deadline()), (None, Some(ms(3000))));
        assert!(t.next(ms(3000)).unwrap().0.unwrap().starts_with(MARKS[BARS]));
        // The next has no line; one in its place keeps the line it has.
        t.show(&[map(0)], ms(3200));
        assert_eq!(t.before(&title, Some("One"), ms(4000)), kept);
        assert_eq!(t.next(ms(4000)).unwrap().0.as_deref(), Some("flint_pic_t_One\n§r"));
        assert_eq!(t.before(&line, Some("below"), ms(4100)), kept);
        assert_eq!(t.before(&title, Some("Two"), ms(4200)), kept);
        assert_eq!(t.next(ms(4200)).unwrap().0.as_deref(), Some("flint_pic_t_Two\n§rbelow"));
        // Words without room there have the screen for themselves, with their own line.
        assert_eq!(t.before(&line, Some("its line"), ms(4300)), kept);
        let long = "a".repeat(WORDS_ROOM[0] + 1);
        let alone = t.before(&title, Some(&long), ms(4300));
        assert_eq!((alone.subtitle.as_deref(), alone.kept), (Some("its line"), false));
        assert_eq!((t.next(ms(6500)), t.deadline()), (None, Some(ms(6550))));
        assert_eq!(t.next(ms(6550)).unwrap().0, None, "no words are left to take off");
        // Taken off early, and with the last picture gone they still have their time.
        assert_eq!(t.before(&title, Some("Three"), ms(7000)), kept);
        t.clear(false, ms(7100));
        assert_eq!(t.next(ms(7100)).unwrap().0, None);
        assert_eq!(t.before(&title, Some("Four"), ms(8000)), kept);
        t.show(&[], ms(8000));
        assert!(t.next(ms(8000)).unwrap().0.is_some() && t.next(ms(8150)).is_none());
        assert_eq!(t.next(ms(10_000)), Some((Some(String::new()), MARKS[BARS].into())));
        assert_eq!(t.deadline(), None);
        assert!(!fits("a\nb", 9) && fits("§l§aabc", 3) && !fits("森の中", 5));
    }

    /// However short the title was that took its place, a picture is back right after it.
    #[test]
    fn pictures_come_back_as_soon_as_there_is_room() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let mut t = Titles { on: true, ..Default::default() };
        t.show(&[picture(ScreenCorner::TopRight, 0, 0, 1, 0xff0000)], t0);
        assert!(said(&mut t, t0).is_some() && t.picture() == Some(PICTURE_TIMES));
        t.times([0, 10, 0]);
        t.title(ms(400));
        assert_eq!((said(&mut t, ms(1100)), t.deadline()), (None, Some(ms(1150))));
        assert!(said(&mut t, ms(1150)).unwrap().starts_with(MARKS[2]) && t.picture() == Some(PICTURE_TIMES));
        // `/title clear` takes the picture off, too.
        assert_eq!(t.deadline(), Some(ms(4150)));
        t.clear(false, ms(2000));
        assert_eq!((t.deadline(), t.times), (Some(ms(2000)), [0, 10, 0]));
        // After a live update both kinds say their times once more.
        t.resumed();
        assert_eq!((t.title(ms(2100)), t.title(ms(2100))), (Some([0, 10, 0]), None));
        t.resumed();
        assert_eq!((t.picture(), t.picture()), (Some(PICTURE_TIMES), None));
    }

    /// Names and what they stand for: `$` of the file, `#` of the game and of a control.
    type Scope = BTreeMap<String, String>;

    /// Works out a sum as the pack's bindings have them: `not`, `and`, `=`, `-`, and texts.
    fn work_out(words: &mut std::iter::Peekable<std::slice::Iter<String>>, scope: &Scope) -> String {
        fn part(words: &mut std::iter::Peekable<std::slice::Iter<String>>, scope: &Scope) -> String {
            match words.next().expect("a part").as_str() {
                "not" => truth(part(words, scope).is_empty()),
                "(" => {
                    let out = work_out(words, scope);
                    assert_eq!(words.next().map(String::as_str), Some(")"));
                    out
                }
                text if text.starts_with('\'') => text.trim_matches('\'').to_string(),
                name => scope.get(name).unwrap_or_else(|| panic!("no {name}")).clone(),
            }
        }
        fn truth(b: bool) -> String {
            if b { "true" } else { "" }.to_string()
        }
        let mut out = part(words, scope);
        while let Some(sign) = words.next_if(|w| *w != ")") {
            let other = part(words, scope);
            out = match sign.as_str() {
                "-" => out.replace(&other, ""),
                "=" => truth(out == other),
                "and" => truth(!out.is_empty() && !other.is_empty()),
                _ => panic!("{sign}"),
            };
        }
        out
    }

    fn value(sum: &str, scope: &Scope) -> String {
        let words: Vec<String> = sum.replace('(', " ( ").replace(')', " ) ").split_whitespace().map(String::from).collect();
        work_out(&mut words.iter().peekable(), scope)
    }

    /// What a control of the pack's shows (place by place) on a screen that has just opened, with
    /// the game's texts in `scope`. What a control keeps for itself begins with the title that is
    /// there: that is how four maps came about on an Xbox (2027-01-02).
    fn shown(hud: &Json, name: &str, own: &Json, mut scope: Scope, at: &str, out: &mut Vec<(String, String)>) -> Scope {
        let (id, base) = name.split_once('@').unwrap_or((name, ""));
        let at = format!("{at}/{id}");
        // What it is made from, and that from what, with what stands nearer on top.
        let mut all = own.as_object().unwrap().clone();
        let mut next = base.to_string();
        while let Some(from) = next.strip_prefix("hud.") {
            let (key, def) = hud.as_object().unwrap().iter().find(|(k, _)| k.split('@').next() == Some(from)).expect("it is in the pack");
            for (k, v) in def.as_object().unwrap() {
                all.entry(k.clone()).or_insert_with(|| v.clone());
            }
            next = key.split_once('@').map_or("", |(_, b)| b).to_string();
        }
        for (k, v) in all.iter().filter(|(k, _)| k.starts_with('$')) {
            scope.insert(k.split('|').next().unwrap().to_string(), v.as_str().unwrap_or("").to_string());
        }
        let bindings = all.get("bindings").and_then(Json::as_array).cloned().unwrap_or_default();
        let text = |b: &Json, key: &str| b[key].as_str().map(String::from);
        let mut mine = scope.clone();
        for b in &bindings {
            if let (Some(from), Some(to)) = (text(b, "binding_name"), text(b, "binding_name_override")) {
                mine.insert(to, scope[&from].clone());
            }
        }
        let children: Vec<(String, Json)> = all.get("controls").and_then(Json::as_array).into_iter().flatten().flat_map(|c| c.as_object().unwrap().clone()).collect();
        let mut below = Vec::new();
        for (child, own) in &children {
            let theirs = shown(hud, child, own, scope.clone(), &at, &mut below);
            if bindings.iter().any(|b| b["source_control_name"] == child.as_str()) {
                mine.extend(theirs.into_iter().filter(|(k, _)| k != "#visible"));
            }
        }
        for b in &bindings {
            if let (Some(sum), Some(to)) = (text(b, "source_property_name"), text(b, "target_property_name")) {
                let v = value(&sum, &mine);
                mine.insert(to, v);
            }
        }
        if mine.get("#visible").is_none_or(|v| !v.is_empty()) {
            out.append(&mut below);
            if all.get("type").is_some_and(|t| t == "label") && !mine["#text"].is_empty() {
                out.push((at, mine["#text"].clone()));
            }
        }
        mine
    }

    /// A screen may open while a picture is the title (after some joins it does): the picture is in
    /// its own corner then, and nowhere else.
    #[test]
    fn a_screen_that_opens_late_draws_a_picture_once() {
        let files: BTreeMap<String, Vec<u8>> = crate::plugin::zip::read(&pack().zip).into_iter().collect();
        let hud: Json = serde_json::from_slice(&files["ui/hud_screen.json"]).unwrap();
        let places = hud["root_panel"]["modifications"][0]["value"].as_array().unwrap();
        let drawn = |title: &str, subtitle: &str| {
            let scope = Scope::from([("#hud_title_text_string".to_string(), title.to_string()), ("#hud_subtitle_text_string".to_string(), subtitle.to_string())]);
            let mut out = Vec::new();
            for (name, own) in places.iter().flat_map(|p| p.as_object().unwrap()) {
                shown(&hud, name, own, scope.clone(), "", &mut out);
            }
            out
        };
        for (mark, place) in [(MARKS[0], "left"), (MARKS[1], "middle"), (MARKS[2], "right"), (FULL_MARK, "full")] {
            let got = drawn(&format!("{mark}map"), "");
            assert!(got.iter().all(|(at, text)| at.starts_with(&format!("/flint_picture_{place}/")) && text == "map"), "{mark}: {got:?}");
            assert_eq!(got.len(), 2, "the picture, and once more to fill its gaps");
            assert_eq!(drawn(mark, ""), [], "it was taken away");
        }
        assert_eq!(drawn("A real title", "and its line"), []);
        assert_eq!(drawn("", ""), []);
    }

    #[test]
    fn the_pack_holds_every_character_and_knows_the_marks() {
        let files: BTreeMap<String, Vec<u8>> = crate::plugin::zip::read(&pack().zip).into_iter().collect();
        let hud = std::str::from_utf8(&files["ui/hud_screen.json"]).unwrap();
        for m in MARKS.iter().chain([&FULL_MARK]) {
            let text = if m == &MARKS[BARS] { "subtitle" } else { "title" };
            assert_eq!(hud.matches(&format!("#hud_{text}_text_string - '{m}')")).count(), 2, "its text, and whether it shows");
            assert!(m.starts_with("flint_pic_"));
        }
        assert_eq!(hud.matches(&format!("#hud_subtitle_text_string - '{WORDS_MARK}')")).count(), 3, "its text, and whether the words and the bars show");
        serde_json::from_str::<serde_json::Value>(hud).expect("json without comments");
        for n in (0..CLEAR + 1).filter(|n| color(*n).is_some() || *n == CLEAR) {
            assert!(char::from_u32(FIRST + n).is_some());
        }
        let sheet = Image::decode_png(&files["font/glyph_E8.png"]).unwrap();
        assert_eq!((sheet.w, sheet.h), (256, 256));
        // The second character: painted 9 wide and 10 high, nothing around it.
        assert_eq!([sheet.get(16, 0)[3], sheet.get(24, 9)[3], sheet.get(25, 0)[3], sheet.get(16, 10)[3]], [255, 255, 0, 0]);
        let last = Image::decode_png(&files["font/glyph_EF.png"]).unwrap();
        let line: Vec<u8> = (240..250).map(|x| last.get(x, 240)[3]).collect();
        assert_eq!(line, [[DOT; 9].as_slice(), &[0]].concat(), "a clear one is painted from the first column to the ninth");
        assert_eq!(last.get(240, 241)[3], 0);
    }
}
