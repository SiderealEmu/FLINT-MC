//! Pictures over the hearts and the hunger bar (`plugin::pictures::low_text`). The one text that
//! stands at a fixed place from the lower edge of the screen is the one above the hotbar, which
//! shows for three seconds and fades in the last. So the pictures are said again before that, and
//! have to share it with what else is written there: they go along with words whose width is known,
//! and make way for others until those are nearly gone.

use super::Play;
use crate::java::packets::cb;
use crate::nbt::Tag;
use crate::plugin::ScreenPicture;
use crate::plugin::pictures;
use crate::text::Text;
use std::time::{Duration, Instant};

/// (`Gui.setOverlayMessage`: 60 ticks, and it fades in the last 20.)
const AGAIN: Duration = Duration::from_millis(1500);
/// How long words have the place: they are half gone by then.
const WORDS: Duration = Duration::from_millis(2500);

#[derive(Default)]
pub(super) struct Low {
    pictures: Vec<ScreenPicture>,
    /// What else is written there, how wide it is if that is known, and until when.
    words: Option<(Text, Option<i32>, Instant)>,
    /// When the pictures have to be said (again).
    due: Option<Instant>,
}

impl Low {
    /// The player's pictures over the bars are these now.
    fn show(&mut self, pictures: Vec<ScreenPicture>, now: Instant) {
        if pictures.len() == self.pictures.len() && pictures.iter().zip(&self.pictures).all(|(a, b)| pictures::same(a, b)) {
            return;
        }
        self.pictures = pictures;
        // (Words nobody knows the width of come first.)
        self.due = Some(match &self.words {
            Some((_, None, until)) => now.max(*until),
            _ => now,
        });
    }

    /// Something is written there: what to send in its place.
    fn with(&mut self, words: &Text, now: Instant) -> Option<Text> {
        if self.pictures.is_empty() {
            // (Pictures may come before it is gone.)
            self.words = Some((words.clone(), width(words), now + WORDS));
            return None;
        }
        let wide = width(words);
        self.words = Some((words.clone(), wide, now + WORDS));
        self.due = Some(now + WORDS);
        wide.map(|w| pictures::low_text(&self.pictures, Some((words, w))))
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.due
    }

    /// The text to send now, if it is time for one.
    fn next(&mut self, now: Instant) -> Option<Text> {
        self.due.filter(|due| *due <= now)?;
        self.words.take_if(|(_, _, until)| *until <= now);
        let words = self.words.as_ref().and_then(|(t, w, until)| Some((t, (*w)?, *until)));
        let text = pictures::low_text(&self.pictures, words.map(|(t, w, _)| (t, w)));
        self.due = (!self.pictures.is_empty()).then(|| words.map_or(now + AGAIN, |(.., until)| until));
        Some(text)
    }
}

/// How wide the game draws a text of plain letters, in its own font. None: it has others, or is
/// put together, or is in the player's language.
fn width(t: &Text) -> Option<i32> {
    let Tag::String(s) = &t.0 else { return None };
    let (mut wide, mut bold) = (0, false);
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            match chars.next()?.to_ascii_lowercase() {
                'l' => bold = true,
                '0'..='9' | 'a'..='f' | 'r' => bold = false,
                _ => {}
            }
            continue;
        }
        wide += i32::from(bold)
            + match c {
                '!' | '\'' | ',' | '.' | ':' | ';' | 'i' | '|' => 2,
                '`' | 'l' => 3,
                ' ' | '"' | '(' | ')' | '*' | 'I' | '[' | ']' | 't' | '{' | '}' => 4,
                '<' | '>' | 'f' | 'k' => 5,
                '@' | '~' => 7,
                '!'..='~' => 6,
                _ => return None,
            };
    }
    Some(wide)
}

impl Play {
    pub(super) fn show_low(&mut self, list: &[ScreenPicture]) {
        let own = list.iter().filter(|p| pictures::on_a_bar(p)).cloned().collect();
        self.low.show(own, Instant::now());
        self.low_turn();
    }

    /// Something is to be written above the hotbar: this is what is sent of it, if not itself.
    pub(super) fn with_low(&mut self, words: &Text) -> Option<Text> {
        self.low.with(words, Instant::now())
    }

    /// Runs after every turn of the connection's loop.
    pub(super) fn low_turn(&mut self) {
        if let Some(text) = self.low.next(Instant::now()) {
            self.c.send(cb::SET_ACTION_BAR_TEXT, |b| super::cmd::put_text(b, &text));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::ScreenCorner;
    use crate::plugin::pictures::tests::draw_low;

    fn dot(corner: ScreenCorner, x: i32) -> ScreenPicture {
        ScreenPicture { width: 1, height: 1, pixels: vec![0xffff_0000], corner, x, y: 8 }
    }

    #[test]
    fn pictures_stand_over_the_bars_whatever_is_written() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut low = Low::default();
        assert_eq!(low.with(&Text::plain("Hi"), t0), None);
        low.show(vec![dot(ScreenCorner::Hearts, 0), dot(ScreenCorner::HungerBar, 80)], ms(100));
        // The first pixel of the hearts' last row, and the last of the drumsticks'. That row is 31
        // pixels from the lower edge: 44 below the row that a boss bar's title has first.
        let want = vec![(-91, 44), (90, 44)];
        // "Hi" is 8 wide, so it begins 4 left of the middle.
        assert_eq!(draw_low(&low.next(ms(100)).unwrap(), 8), want);
        assert_eq!(low.deadline(), Some(ms(2500)), "until the words are gone");
        assert_eq!(draw_low(&low.next(ms(2500)).unwrap(), 0), want);
        assert_eq!(low.deadline(), Some(ms(4000)));
        // An odd width.
        assert_eq!(draw_low(&low.with(&Text::plain("§aHi!§lI"), ms(3000)).unwrap(), 15), want);
        // Nobody knows how wide this one is.
        assert_eq!(low.with(&Text::plain("Größe"), ms(3100)), None);
        low.show(vec![dot(ScreenCorner::Hearts, 0)], ms(3200));
        assert_eq!((low.next(ms(3200)), low.deadline()), (None, Some(ms(5600))));
        assert_eq!(draw_low(&low.next(ms(5600)).unwrap(), 0), want[..1]);
        // Beside the hotbar: 97 from the middle, and the first row is 20 from the lower edge.
        let sign = ScreenPicture { y: 0, ..dot(ScreenCorner::BesideHotbar, 2) };
        low.show(vec![sign], ms(5650));
        assert_eq!(draw_low(&low.next(ms(5650)).unwrap(), 0), [(99, 55)]);
        // The last one is wiped off, and that was it.
        low.show(Vec::new(), ms(5700));
        assert_eq!(draw_low(&low.next(ms(5700)).unwrap(), 0), []);
        assert_eq!(low.deadline(), None);
    }
}
