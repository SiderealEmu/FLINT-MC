//! Pictures plugins put on a player's screen, for Bedrock clients.
//!
//! Bedrock's screens are drawn from files a pack may add to, and what a server can put in
//! them is text. So, much as for Java, a picture is text in characters of the pack's own.
//! There is no colour to give a character (text has the 16 of chat), so each colour has one:
//! `font/glyph_E8.png` to `glyph_EF.png` hold a pixel of each of 2028 colours, and a
//! picture's are shown as the nearest. The text goes as a title, the one text of any
//! length, with a mark in front. `ui/hud_screen.json` of the pack keeps marked titles from
//! showing as titles, and draws them in their corner: the title of the moment as it is, and
//! the last of each mark, which it keeps, while another title shows. (`Titles` sees to it that
//! a picture does not cut a real one short.) What lies over the hearts and the hunger bar goes
//! as the subtitle: a client has one title at a time, and on real devices what is kept has not
//! been seen to show, so as titles these took a map off the screen.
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
        ScreenCorner::Hearts | ScreenCorner::HungerBar => BARS,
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
    // (Over a bar it is as wide as that: the hunger bar's is put down by its right end.)
    let w = match at {
        1 => half * 2,
        3.. => super::BAR_SIZE[0] as i32,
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

/// The rows over the hearts, and below them those over the hunger bar: each label shows its half.
fn bars(pictures: &[&ScreenPicture]) -> String {
    let mut out = String::new();
    for bar in [ScreenCorner::Hearts, ScreenCorner::HungerBar] {
        let here: Vec<&ScreenPicture> = pictures.iter().filter(|p| p.corner as u8 == bar as u8).copied().collect();
        let text = rows(BARS, &here);
        let mut lines = text.split('\n');
        for _ in 0..super::BAR_SIZE[1] {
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

/// What a client's titles are busy with: which pictures it still has to be sent, and when it
/// may be sent one.
pub struct Titles {
    /// The client has the pack.
    pub on: bool,
    /// The last is the picture that fills the screen, the one before it what lies over the bars.
    corners: [Corner; MARKS.len() + 1],
    /// The client's subtitle is, or may be, what lies over the bars.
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
        Titles { on: false, corners: Default::default(), under: false, busy: None, held: None, sent: None, times: TIMES, for_pictures: Some(false) }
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
            if text != c.text {
                *c = Corner { text, due: Some(now) };
            }
        }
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
        let ticks: i64 = self.times.iter().map(|t| i64::from((*t).max(0))).sum();
        // (A moment more, for the way there. No title is longer than an hour here.)
        self.busy = Some(now + Duration::from_millis((ticks * 50 + 250).clamp(0, 3_600_000) as u64));
        self.again(now);
        (self.for_pictures.replace(false) != Some(false)).then_some(self.times)
    }

    /// A real title, subtitle or text above the hotbar goes to the client: the times to send first,
    /// if it has others, and whether what is over the bars has to be taken out of the subtitle.
    pub fn before(&mut self, kind: &TitleKind, now: Instant) -> (Option<[i32; 3]>, bool) {
        if *kind == TitleKind::ActionBar {
            return (None, false);
        }
        (self.title(now), std::mem::take(&mut self.under) && *kind == TitleKind::Title)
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
            Some(format!("{}{}", MARKS[BARS], bars.text))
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
        assert_eq!(t.before(&TitleKind::ActionBar, ms(7010)), (None, false), "that has a line of its own");
        assert_eq!(t.before(&TitleKind::Title, ms(7010)), (Some(TIMES), true));
        assert_eq!(t.before(&TitleKind::Title, ms(7020)), (None, false));
        t.clear(false, ms(7100));
        assert!(t.next(ms(7200)).unwrap().0.is_some());
        assert!(!t.before(&TitleKind::Subtitle, ms(7210)).1, "a real one takes its place");
        t.clear(false, ms(7220));
        assert!(t.next(ms(7360)).unwrap().0.is_some());
        t.show_full(Some(&FullPicture { width: 1, height: 1, scale: 2, pixels: vec![0] }), ms(7510));
        assert_eq!(t.next(ms(7510)).unwrap().0.as_deref(), Some(""));
        t.show_full(None, ms(7660));
        assert_eq!(t.next(ms(7660)).unwrap(), (None, FULL_MARK.into()));
        assert!(t.next(ms(7810)).unwrap().0.unwrap().starts_with(MARKS[BARS]));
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

    #[test]
    fn the_pack_holds_every_character_and_knows_the_marks() {
        let files: BTreeMap<String, Vec<u8>> = crate::plugin::zip::read(&pack().zip).into_iter().collect();
        let hud = std::str::from_utf8(&files["ui/hud_screen.json"]).unwrap();
        for m in MARKS.iter().chain([&FULL_MARK]) {
            let bars = m == &MARKS[BARS];
            assert_eq!(hud.matches(&format!("\"$mark\": \"{m}\"")).count(), usize::from(!bars));
            let text = if bars { "subtitle" } else { "title" };
            assert_eq!(hud.matches(&format!("#hud_{text}_text_string - '{m}')")).count(), 2, "its text, and whether it shows");
            assert!(m.starts_with("flint_pic_"));
        }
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
