//! What a terminal sends for the keys that are pressed.

/// A key, as far as a line of text is concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Tab,
    BackTab,
    Backspace,
    /// The key of that name, and Ctrl+D.
    Delete,
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    Home,
    End,
    /// Ctrl+W, Alt+D, Ctrl+U, Ctrl+K: cut the word before, the word after, all before, all after.
    CutWord,
    CutNextWord,
    CutBefore,
    CutAfter,
    /// Ctrl+Y: what was cut last.
    Paste,
    /// Ctrl+L.
    Clear,
}

/// Makes keys of bytes. One key may be several of them, and they may come one by one.
#[derive(Default)]
pub struct Keys(Vec<u8>);

enum Read {
    /// So many bytes were a key, or nothing that matters here.
    Took(usize, Option<Key>),
    /// The rest is still to come.
    More,
}

impl Keys {
    pub fn read(&mut self, bytes: &[u8]) -> Vec<Key> {
        self.0.extend_from_slice(bytes);
        let (mut at, mut keys) = (0, Vec::new());
        while at < self.0.len() {
            match one(&self.0[at..]) {
                Read::Took(n, key) => {
                    at += n;
                    keys.extend(key);
                }
                Read::More => break,
            }
        }
        self.0.drain(..at);
        // (No key is this long: whatever it is, it does not end.)
        if self.0.len() > 64 {
            self.0.clear();
        }
        keys
    }

    /// Whether a key has begun that may have been the Esc key alone.
    pub fn begun(&self) -> bool {
        !self.0.is_empty()
    }

    /// Nothing more came: it was the Esc key, which does nothing.
    pub fn forget(&mut self) {
        self.0.clear();
    }
}

fn one(b: &[u8]) -> Read {
    let key = match b[0] {
        0x1b => return escape(b),
        b'\r' | b'\n' => Key::Enter,
        b'\t' => Key::Tab,
        0x08 | 0x7f => Key::Backspace,
        0x01 => Key::Home,
        0x02 => Key::Left,
        0x04 => Key::Delete,
        0x05 => Key::End,
        0x06 => Key::Right,
        0x0b => Key::CutAfter,
        0x0c => Key::Clear,
        0x0e => Key::Down,
        0x10 => Key::Up,
        0x15 => Key::CutBefore,
        0x17 => Key::CutWord,
        0x19 => Key::Paste,
        0..0x20 => return Read::Took(1, None),
        first => {
            let len = match first {
                0..0x80 => 1,
                0xc2..0xe0 => 2,
                0xe0..0xf0 => 3,
                0xf0..0xf5 => 4,
                _ => return Read::Took(1, None),
            };
            // (As much of it as is there has to be right.)
            return match std::str::from_utf8(&b[..len.min(b.len())]) {
                Ok(s) => Read::Took(len, s.chars().next().filter(|c| !c.is_control()).map(Key::Char)),
                Err(e) if e.error_len().is_none() && b.len() < len => Read::More,
                Err(_) => Read::Took(1, None),
            };
        }
    };
    Read::Took(1, Some(key))
}

/// Keys that begin with Esc: `ESC [ 1 ; 5 C` is Ctrl and the right arrow.
fn escape(b: &[u8]) -> Read {
    let arrow = |last: u8, word: bool| match last {
        b'A' => Some(Key::Up),
        b'B' => Some(Key::Down),
        b'C' if word => Some(Key::WordRight),
        b'D' if word => Some(Key::WordLeft),
        b'C' => Some(Key::Right),
        b'D' => Some(Key::Left),
        b'H' => Some(Key::Home),
        b'F' => Some(Key::End),
        _ => None,
    };
    match b.get(1) {
        None => Read::More,
        Some(b'[') => {
            let Some(end) = b[2..].iter().position(|c| (0x40..0x7f).contains(c)) else {
                return if b[2..].iter().all(|c| (0x20..0x40).contains(c)) { Read::More } else { Read::Took(2, None) };
            };
            let numbers: Vec<u16> = b[2..2 + end].split(|c| *c == b';').map(|n| std::str::from_utf8(n).ok().and_then(|n| n.parse().ok()).unwrap_or(0)).collect();
            // (1 and what is held: 1 Shift, 2 Alt, 4 Ctrl.)
            let held = numbers.get(1).map_or(0, |n| n.saturating_sub(1));
            let key = match (b[2 + end], numbers[0]) {
                (b'Z', _) => Some(Key::BackTab),
                (b'~', 1 | 7) => Some(Key::Home),
                (b'~', 4 | 8) => Some(Key::End),
                (b'~', 3) => Some(if held & 6 != 0 { Key::CutNextWord } else { Key::Delete }),
                (last, _) => arrow(last, held & 6 != 0),
            };
            Read::Took(3 + end, key)
        }
        Some(b'O') => match b.get(2) {
            None => Read::More,
            Some(last) => Read::Took(3, arrow(*last, false)),
        },
        Some(b'b') => Read::Took(2, Some(Key::WordLeft)),
        Some(b'f') => Read::Took(2, Some(Key::WordRight)),
        Some(b'd') => Read::Took(2, Some(Key::CutNextWord)),
        Some(0x08 | 0x7f) => Read::Took(2, Some(Key::CutWord)),
        // (The Esc key, and then another one.)
        Some(..0x20) => Read::Took(1, None),
        Some(_) => Read::Took(2, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_from_what_terminals_send() {
        let read = |b: &[u8]| Keys::default().read(b);
        assert_eq!(read("aß€😀\r".as_bytes()), [Key::Char('a'), Key::Char('ß'), Key::Char('€'), Key::Char('😀'), Key::Enter]);
        assert_eq!(read(b"\x1b[A\x1b[B\x1b[C\x1b[D\x1bOA\x1bOH"), [Key::Up, Key::Down, Key::Right, Key::Left, Key::Up, Key::Home]);
        assert_eq!(read(b"\x1b[1;5C\x1b[1;3D\x1b[1;2C\x1bb\x1bf"), [Key::WordRight, Key::WordLeft, Key::Right, Key::WordLeft, Key::WordRight]);
        assert_eq!(read(b"\x1b[H\x1b[F\x1b[1~\x1b[4~\x1b[3~\x1b[3;5~\x1b[Z"), [Key::Home, Key::End, Key::Home, Key::End, Key::Delete, Key::CutNextWord, Key::BackTab]);
        assert_eq!(read(b"\t\x7f\x08\x17\x15\x0b\x19\x0c"), [Key::Tab, Key::Backspace, Key::Backspace, Key::CutWord, Key::CutBefore, Key::CutAfter, Key::Paste, Key::Clear]);
        // What says nothing here is passed over whole: F5, page up, a paste's frame, half letters.
        assert_eq!(read(b"\x1b\x0c\x1b\r\x1b\x1b[A"), [Key::Clear, Key::Enter, Key::Up]);
        assert_eq!(read(b"\x1b[15~\x1b[5~\x1b[200~x\x1b[201~\xff\xc3y\x00"), [Key::Char('x'), Key::Char('y')]);
    }

    #[test]
    fn a_key_may_come_in_pieces() {
        let mut keys = Keys::default();
        let mut all = Vec::new();
        for b in "é\x1b[1;5D😀".as_bytes() {
            all.extend(keys.read(&[*b]));
        }
        assert_eq!(all, [Key::Char('é'), Key::WordLeft, Key::Char('😀')]);
        assert!(!keys.begun());
        assert!(keys.read(b"\x1b").is_empty() && keys.begun());
        keys.forget();
        assert_eq!(keys.read(b"[A"), [Key::Char('['), Key::Char('A')]);
        assert!(keys.read(&[b"\x1b[".as_slice(), &[b'1'; 100]].concat()).is_empty() && !keys.begun());
    }
}
