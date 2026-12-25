//! The line that is being typed: its text, where the cursor is, what was typed before, and what
//! Tab does.

use super::keys::Key;

/// So many earlier lines are kept.
pub const KEPT: usize = 500;

const PROMPT: &str = "> ";

#[derive(Default)]
pub struct Editor {
    text: Vec<char>,
    /// The cursor stands before this character.
    at: usize,
    /// The first character that is shown: a long line moves along with the cursor.
    first: usize,
    /// Earlier lines, the last one last, and which of them is looked at (their number: none).
    earlier: Vec<String>,
    place: usize,
    /// What was typed before Up was pressed.
    draft: Vec<char>,
    cut: Vec<char>,
    /// The words Tab goes through one after the other.
    round: Option<Round>,
}

struct Round {
    /// Where in the line the words go.
    start: usize,
    words: Vec<String>,
    at: Option<usize>,
}

/// What a key asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Then {
    Nothing,
    /// The line looks different now.
    Draw,
    /// Enter: this is to be run.
    Run(String),
    /// Tab: how can the text up to the cursor go on?
    Ask(String),
    /// Show these words, there is more than one way.
    Show(Vec<String>),
    /// An empty screen.
    Clear,
}

impl Editor {
    pub fn new(earlier: Vec<String>, typed: &str) -> Editor {
        let text: Vec<char> = typed.chars().filter(|c| !c.is_control()).collect();
        Editor { at: text.len(), text, place: earlier.len(), earlier, ..Default::default() }
    }

    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    pub fn earlier(&self) -> &[String] {
        &self.earlier
    }

    pub fn key(&mut self, key: Key) -> Then {
        if let (Key::Tab | Key::BackTab, Some(r)) = (key, &mut self.round) {
            let n = r.words.len();
            let i = match (r.at, key) {
                (None, Key::Tab) => 0,
                (None, _) => n - 1,
                (Some(i), Key::Tab) => (i + 1) % n,
                (Some(i), _) => (i + n - 1) % n,
            };
            r.at = Some(i);
            let (start, word) = (r.start, r.words[i].clone());
            self.put(start, &word);
            return Then::Draw;
        }
        self.round = None;
        match key {
            Key::Char(c) => {
                self.text.insert(self.at, c);
                self.at += 1;
            }
            Key::Enter => {
                let whole = self.text();
                let line = whole.trim();
                self.text.clear();
                (self.at, self.first) = (0, 0);
                self.draft.clear();
                // (As in a shell: one that begins with a blank is not remembered.)
                if !line.is_empty() && !whole.starts_with(' ') && self.earlier.last().is_none_or(|l| l != line) {
                    self.earlier.push(line.to_string());
                    if self.earlier.len() > KEPT {
                        self.earlier.remove(0);
                    }
                }
                self.place = self.earlier.len();
                return Then::Run(line.to_string());
            }
            Key::Tab => return Then::Ask(self.text[..self.at].iter().collect()),
            Key::BackTab => return Then::Nothing,
            Key::Backspace => self.cut(self.at.saturating_sub(1), self.at, false),
            Key::Delete => self.cut(self.at, (self.at + 1).min(self.text.len()), false),
            Key::Left => self.at = self.at.saturating_sub(1),
            Key::Right => self.at = (self.at + 1).min(self.text.len()),
            Key::WordLeft => self.at = self.word_before(),
            Key::WordRight => self.at = self.word_after(),
            Key::Home => self.at = 0,
            Key::End => self.at = self.text.len(),
            Key::CutWord => self.cut(self.word_before(), self.at, true),
            Key::CutNextWord => self.cut(self.at, self.word_after(), true),
            Key::CutBefore => self.cut(0, self.at, true),
            Key::CutAfter => self.cut(self.at, self.text.len(), true),
            Key::Paste => {
                let cut = self.cut.clone();
                self.text.splice(self.at..self.at, cut.iter().copied());
                self.at += cut.len();
            }
            Key::Up | Key::Down => {
                let to = if key == Key::Up { self.place.checked_sub(1) } else { Some(self.place + 1) };
                let Some(to) = to.filter(|to| *to <= self.earlier.len()) else { return Then::Nothing };
                if self.place == self.earlier.len() {
                    self.draft = std::mem::take(&mut self.text);
                }
                self.text = self.earlier.get(to).map_or_else(|| std::mem::take(&mut self.draft), |l| l.chars().collect());
                (self.place, self.at) = (to, self.text.len());
            }
            Key::Clear => return Then::Clear,
        }
        Then::Draw
    }

    /// The answer to `Then::Ask`: the words that may stand from `start` to the cursor.
    pub fn offer(&mut self, start: usize, words: Vec<String>) -> Then {
        let start = start.min(self.at);
        let typed: String = self.text[start..self.at].iter().collect();
        match &words[..] {
            [] => Then::Nothing,
            [word] => {
                // (A blank after it, so that the next word can follow, but not after `minecraft:`.)
                let whole = word.ends_with(|c: char| c.is_alphanumeric() || "\"'~^*]}".contains(c)) && self.at == self.text.len();
                let same = *word == typed;
                self.put(start, word);
                if whole && !same {
                    self.text.push(' ');
                    self.at += 1;
                }
                if same { Then::Nothing } else { Then::Draw }
            }
            [first, rest @ ..] => {
                let mut len = first.len();
                for w in rest {
                    len = first.char_indices().zip(w.chars()).find(|((_, a), b)| a != b).map_or(first.len().min(w.len()), |((i, _), _)| i).min(len);
                }
                let shared = &first[..len];
                // (`ston` may have become `minecraft:stone`.)
                if shared.len() > typed.len() && shared.to_lowercase().contains(&typed.to_lowercase()) {
                    let shared = shared.to_string();
                    self.put(start, &shared);
                    return Then::Draw;
                }
                self.round = Some(Round { start, words: words.clone(), at: None });
                Then::Show(words)
            }
        }
    }

    /// Write `word` where the line has what stands between `start` and the cursor.
    fn put(&mut self, start: usize, word: &str) {
        self.text.splice(start..self.at, word.chars());
        self.at = start + word.chars().count();
    }

    fn cut(&mut self, from: usize, to: usize, keep: bool) {
        let cut: Vec<char> = self.text.drain(from..to).collect();
        self.at = from;
        if keep && !cut.is_empty() {
            self.cut = cut;
        }
    }

    fn word_before(&self) -> usize {
        let before = &self.text[..self.at];
        let end = before.iter().rposition(|c| c.is_alphanumeric()).map_or(0, |i| i + 1);
        before[..end].iter().rposition(|c| !c.is_alphanumeric()).map_or(0, |i| i + 1)
    }

    fn word_after(&self) -> usize {
        let after = &self.text[self.at..];
        let start = after.iter().position(|c| c.is_alphanumeric()).unwrap_or(after.len());
        self.at + after[start..].iter().position(|c| !c.is_alphanumeric()).map_or(after.len(), |i| start + i)
    }

    /// What a terminal of this width shows, and in which column the cursor stands then.
    pub fn view(&mut self, width: usize) -> (String, usize) {
        // (The last column stays free: a full line would begin another one.)
        let room = width.saturating_sub(PROMPT.len() + 1).max(4);
        let wide = |t: &[char]| t.iter().map(|c| width_of(*c)).sum::<usize>();
        self.first = self.first.min(self.at);
        while wide(&self.text[self.first..self.at]) >= room {
            self.first += 1;
        }
        // (Back again when there is room for more of the beginning.)
        while self.first > 0 && wide(&self.text[self.first - 1..]) < room {
            self.first -= 1;
        }
        let mut left = room;
        let shown: String = self.text[self.first..]
            .iter()
            .take_while(|c| {
                let fits = width_of(**c) <= left;
                left = left.saturating_sub(width_of(**c));
                fits
            })
            .collect();
        (format!("{PROMPT}{shown}"), PROMPT.len() + wide(&self.text[self.first..self.at]))
    }
}

/// How many columns a character takes.
fn width_of(c: char) -> usize {
    match c as u32 {
        0..0x300 => 1,
        // Marks on the letter before, joiners, direction marks, variation selectors.
        0x300..0x370 | 0x483..0x48a | 0x591..0x5be | 0x610..0x61b | 0x64b..0x660 | 0x200b..0x2010 | 0x202a..0x202f | 0x2060..0x2065 | 0x20d0..0x20f1 | 0xfe00..0xfe10 | 0xfe20..0xfe30 | 0xfeff | 0xe0100..0xe01f0 => 0,
        // Chinese, Japanese and Korean, full-width letters, and pictures.
        0x1100..0x1160 | 0x2e80..0x303f | 0x3041..0xa4d0 | 0xa960..0xa980 | 0xac00..0xd7a4 | 0xf900..0xfb00 | 0xfe30..0xfe70 | 0xff01..0xff61 | 0xffe0..0xffe7 | 0x1f300..0x1f650 | 0x1f680..0x1f700
        | 0x1f900..0x1fb00 | 0x20000..0x3fffe => 2,
        _ => 1,
    }
}

/// Words side by side, as many in a row as fit, each column as wide as its longest word.
pub fn columns(words: &[String], width: usize, most: usize) -> Vec<String> {
    let wide = |s: &str| s.chars().map(width_of).sum::<usize>();
    let shown = &words[..words.len().min(most)];
    let column = shown.iter().map(|w| wide(w)).max().unwrap_or(0) + 2;
    let in_a_row = (width.saturating_sub(1) / column).max(1);
    let rows = shown.len().div_ceil(in_a_row);
    let mut out: Vec<String> = (0..rows)
        .map(|r| {
            let mut line = String::new();
            for w in shown.iter().skip(r).step_by(rows) {
                line.push_str(w);
                line.extend(std::iter::repeat_n(' ', column - wide(w)));
            }
            line.trim_end().to_string()
        })
        .collect();
    if words.len() > shown.len() {
        out.push(format!("... and {} more", words.len() - shown.len()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_in(e: &mut Editor, s: &str) {
        s.chars().for_each(|c| assert_eq!(e.key(Key::Char(c)), Then::Draw));
    }

    fn words(l: &[&str]) -> Vec<String> {
        l.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn a_line_is_written_and_changed() {
        let mut e = Editor::new(Vec::new(), "");
        type_in(&mut e, "give Ann stone 12");
        for k in [Key::WordLeft, Key::WordLeft, Key::CutWord] {
            e.key(k);
        }
        assert_eq!((e.text().as_str(), e.at), ("give stone 12", 5));
        e.key(Key::Paste);
        type_in(&mut e, "@s ");
        assert_eq!(e.text(), "give Ann @s stone 12");
        e.key(Key::End);
        e.key(Key::Backspace);
        e.key(Key::Home);
        e.key(Key::Delete);
        e.key(Key::WordRight);
        assert_eq!((e.text().as_str(), e.at), ("ive Ann @s stone 1", 3));
        e.key(Key::CutAfter);
        assert_eq!(e.key(Key::Enter), Then::Run("ive".into()));
        assert_eq!(e.text(), "");
        // Nothing happens at the ends.
        for k in [Key::Left, Key::Right, Key::Backspace, Key::Delete, Key::WordLeft, Key::WordRight, Key::CutBefore, Key::CutNextWord] {
            e.key(k);
            assert_eq!((e.text().as_str(), e.at), ("", 0));
        }
    }

    #[test]
    fn the_arrows_bring_earlier_lines_back() {
        let mut e = Editor::new(words(&["list"]), "");
        type_in(&mut e, "say 1");
        e.key(Key::Enter);
        type_in(&mut e, "say 1 ");
        e.key(Key::Enter);
        type_in(&mut e, " say secret");
        assert_eq!(e.key(Key::Enter), Then::Run("say secret".into()));
        assert_eq!(e.earlier(), ["list", "say 1"], "the same line twice is one");
        type_in(&mut e, "new");
        e.key(Key::Up);
        assert_eq!(e.text(), "say 1");
        e.key(Key::Up);
        assert_eq!((e.key(Key::Up), e.text().as_str()), (Then::Nothing, "list"));
        type_in(&mut e, "!");
        e.key(Key::Down);
        e.key(Key::Down);
        assert_eq!((e.key(Key::Down), e.text().as_str()), (Then::Nothing, "new"));
        for i in 0..2 * KEPT {
            type_in(&mut e, &i.to_string());
            e.key(Key::Enter);
        }
        assert_eq!(e.earlier().len(), KEPT);
    }

    #[test]
    fn tab_completes_and_goes_round() {
        let mut e = Editor::new(Vec::new(), "gamem");
        assert_eq!(e.key(Key::Tab), Then::Ask("gamem".into()));
        assert_eq!(e.offer(0, words(&["gamemode"])), Then::Draw);
        assert_eq!(e.text(), "gamemode ");
        assert_eq!(e.key(Key::Tab), Then::Ask("gamemode ".into()));
        let modes = words(&["adventure", "creative", "spectator", "survival"]);
        assert_eq!(e.offer(9, modes.clone()), Then::Show(modes));
        for (key, text) in [(Key::Tab, "adventure"), (Key::Tab, "creative"), (Key::BackTab, "adventure"), (Key::BackTab, "survival"), (Key::Tab, "adventure")] {
            assert_eq!((e.key(key), e.text()), (Then::Draw, format!("gamemode {text}")));
        }
        type_in(&mut e, " A");
        // As much as all have in common, whatever the case; in the middle of a line too.
        assert_eq!(e.key(Key::Tab), Then::Ask("gamemode adventure A".into()));
        assert_eq!((e.offer(19, words(&["anna", "annb"])), e.text().as_str()), (Then::Draw, "gamemode adventure ann"));
        let mut e = Editor::new(Vec::new(), "give  1");
        e.key(Key::Left);
        e.key(Key::Left);
        assert_eq!(e.key(Key::Tab), Then::Ask("give ".into()));
        e.offer(5, words(&["Ann"]));
        assert_eq!((e.text().as_str(), e.at), ("give Ann 1", 8));
        assert_eq!(e.offer(5, words(&["Ann"])), Then::Nothing);
        assert_eq!(e.offer(5, Vec::new()), Then::Nothing);
        // What was typed may be in the middle of the words, but it has to stay there.
        let mut e = Editor::new(Vec::new(), "ston");
        assert_eq!((e.offer(0, words(&["minecraft:stone", "minecraft:stonecutter"])), e.text().as_str()), (Then::Draw, "minecraft:stone"));
        let mut e = Editor::new(Vec::new(), "bed");
        assert!(matches!(e.offer(0, words(&["minecraft:bedrock", "minecraft:red_bed"])), Then::Show(_)));
        // Words that begin alike with letters of several bytes.
        let mut e = Editor::new(Vec::new(), "");
        assert_eq!((e.offer(0, words(&["äöü", "äöß"])), e.text().as_str()), (Then::Draw, "äö"));
    }

    #[test]
    fn a_long_line_moves_along() {
        let mut e = Editor::new(Vec::new(), "");
        assert_eq!(e.view(20), ("> ".into(), 2));
        type_in(&mut e, "0123456789abcdefghij");
        // Seventeen columns: the cursor is in the last of them.
        assert_eq!(e.view(20), ("> 456789abcdefghij".into(), 18));
        e.key(Key::Home);
        assert_eq!(e.view(20), ("> 0123456789abcdefg".into(), 2));
        e.key(Key::End);
        e.view(20);
        e.key(Key::CutWord);
        assert_eq!(e.view(20), ("> ".into(), 2));
        type_in(&mut e, "石石石x");
        assert_eq!(e.view(9), ("> 石石x".into(), 7));
        assert_eq!(e.view(80), ("> 石石石x".into(), 9));
        assert!(e.view(0).0.len() > 2);
    }

    #[test]
    fn words_stand_in_columns() {
        let l = words(&["a", "bbb", "cc", "d", "e"]);
        assert_eq!(columns(&l, 12, 9), ["a    d", "bbb  e", "cc"]);
        assert_eq!(columns(&l, 80, 9), ["a    bbb  cc   d    e"]);
        assert_eq!(columns(&l, 1, 2), ["a", "bbb", "... and 3 more"]);
    }
}
