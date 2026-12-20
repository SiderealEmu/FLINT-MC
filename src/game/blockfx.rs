//! Events and requests of the block-interaction features (signs, books, lecterns,
//! jukeboxes, pots, shelves...). They are kept out of the shared `Event` and `ToGame` enums:
//! each of those has one variant that carries these.

/// What the game tells connections.
#[derive(Debug)]
pub enum Fx {
    /// Open the sign editor on the sign at `pos` (`front`: which side). Java is sent the
    /// sign's block (`state`) again first, as vanilla's `openTextEdit` does.
    OpenSign { pos: [i32; 3], front: bool, state: u16 },
    /// A block entity sent again after its block was re-sent to one player (the answer to a
    /// click). Bedrock takes a block update as a fresh block and would show a blank sign;
    /// Java keeps the block entity it has, and vanilla sends it nothing here.
    BlockActor { pos: [i32; 3], state: u16, data: std::sync::Arc<crate::nbt::Compound> },
    /// An arm swing the server decided on (vanilla `SUCCESS_SERVER`): the player's own
    /// client did not predict it, so it is told too.
    Swing { id: i32, offhand: bool },
    /// A sound Bedrock only has by its resource pack name (PlaySound). Java players get
    /// `Event::Sound`.
    BedrockSound { name: &'static str, pos: [f64; 3], volume: f32, pitch: f32 },
}

impl Fx {
    /// Events one connection gets whatever its distance (they are sent to one player).
    pub fn for_one(&self) -> bool {
        matches!(self, Fx::OpenSign { .. } | Fx::BlockActor { .. })
    }
}

/// What clients ask for.
#[derive(Debug)]
pub enum Act {
    /// The sign editor closed: the four lines of one side.
    SignText { pos: [i32; 3], front: bool, lines: [String; 4] },
    /// Bedrock's sign editor closed: the whole text of both sides, each one string with
    /// line breaks (the game knows which side the editor was on).
    BedrockSign { pos: [i32; 3], front: String, back: String },
}

// ---------- Bedrock block actors ----------

pub mod components;

use crate::nbt::{Compound, Tag};

/// The text colour Bedrock gives a sign for each dye (ARGB), in dye order; black is pure
/// black there.
const SIGN_COLORS: [u32; 16] = [
    0xfff0f0f0, 0xfff9801d, 0xffc74ebd, 0xff3ab3da, 0xfffed83d, 0xff80c71f, 0xfff38baa, 0xff474f52, 0xff9d9d97, 0xff169c9c, 0xff8932b8, 0xff3c44aa, 0xff835432, 0xff5e7c16, 0xffb02e26,
    0xff000000,
];

/// Advance of a character in the default font, in pixels (the sign editor's measure).
pub fn char_width(c: char) -> u32 {
    match c {
        '!' | ',' | '.' | ':' | ';' | 'i' | '|' | '\'' => 2,
        'l' | '`' => 3,
        ' ' | 'I' | '[' | ']' | 't' | '"' => 4,
        '(' | ')' | '*' | '<' | '>' | 'f' | 'k' | '{' | '}' => 5,
        '@' | '~' => 7,
        _ => 6,
    }
}

/// The widest line a sign shows, in pixels (`getMaxTextLineWidth`).
pub fn sign_line_width(hanging: bool) -> u32 {
    if hanging { 60 } else { 90 }
}

/// One side of a Java sign as Bedrock's `FrontText`/`BackText`: the four lines joined by
/// line breaks, each cut where Java stops drawing it so Bedrock does not wrap it instead.
fn bedrock_sign_side(side: Option<&Compound>, max_width: u32) -> Compound {
    let mut text = String::new();
    if let Some(Tag::List(_, lines)) = side.and_then(|s| s.get("messages")) {
        for l in lines.iter().take(4) {
            let l = match l {
                Tag::Compound(c) if c.0.len() == 1 && c.0[0].0.is_empty() => &c.0[0].1,
                other => other,
            };
            let line = crate::text::Text(l.clone()).to_legacy();
            let mut width = 0;
            let mut code = false;
            for c in line.chars() {
                if c == '\u{a7}' {
                    code = true;
                } else if code {
                    code = false;
                } else {
                    width += char_width(c);
                    if width > max_width {
                        break;
                    }
                }
                text.push(c);
            }
            text.push('\n');
        }
    }
    // Trailing line breaks would start Bedrock's editor below the text.
    let text = text.trim_end_matches('\n').to_string();
    let color = side.and_then(|s| s.str("color")).and_then(|n| super::banner::DYES.iter().position(|d| *d == n)).unwrap_or(15);
    let mut c = Compound::new();
    c.insert("Text", Tag::String(text));
    c.insert("SignTextColor", Tag::Int(SIGN_COLORS[color] as i32));
    c.insert("IgnoreLighting", Tag::Byte(side.and_then(|s| s.int("has_glowing_text")).is_some_and(|g| g != 0) as i8));
    c.insert("TextOwner", Tag::String(String::new()));
    c
}

/// The Bedrock block actor of a block entity these features own (`ty` is the Java block
/// entity type), from its saved data: signs show their text from it.
pub fn bedrock_actor(ty: &str, x: i32, y: i32, z: i32, be: Option<&Compound>) -> Option<Compound> {
    let mut c = Compound::new();
    match ty {
        "sign" | "hanging_sign" => {
            let hanging = ty == "hanging_sign";
            c.insert("id", Tag::String(if hanging { "HangingSign" } else { "Sign" }.into()));
            let max = sign_line_width(hanging);
            c.insert("FrontText", Tag::Compound(bedrock_sign_side(be.and_then(|b| b.compound("front_text")), max)));
            c.insert("BackText", Tag::Compound(bedrock_sign_side(be.and_then(|b| b.compound("back_text")), max)));
            c.insert("IsWaxed", Tag::Byte(be.and_then(|b| b.int("is_waxed")).is_some_and(|w| w != 0) as i8));
        }
        _ => return None,
    }
    c.insert("x", Tag::Int(x));
    c.insert("y", Tag::Int(y));
    c.insert("z", Tag::Int(z));
    Some(c)
}

/// Whether a Bedrock block actor of these features has to travel inside the chunk: the
/// client cannot work it out from the block (a sign's text).
pub fn in_bedrock_chunk(actor: &Compound) -> bool {
    matches!(actor.str("id"), Some("Sign" | "HangingSign"))
}

/// Text typed into Bedrock's sign editor (one string with line breaks) as Java's four
/// lines: a line too wide for a Java sign wraps at its last space, as Bedrock shows it.
pub fn sign_lines(text: &str, max_width: u32) -> [String; 4] {
    let mut lines: [String; 4] = Default::default();
    let mut i = 0;
    let mut width = 0;
    for c in text.chars() {
        if c == '\r' {
            continue;
        }
        let w = if c == '\n' { 0 } else { char_width(c) };
        if c != '\n' && width + w <= max_width {
            lines[i].push(c);
            width += w;
            continue;
        }
        // Past the fourth line Bedrock's text is not shown: drop it.
        if i == 3 {
            break;
        }
        let mut carry = String::new();
        if c != '\n' {
            if let Some(at) = lines[i].rfind(' ') {
                carry = lines[i][at + 1..].to_string();
                lines[i].truncate(at);
            }
            carry.push(c);
        }
        i += 1;
        width = carry.chars().map(char_width).sum();
        lines[i] = carry;
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bedrock_text_becomes_four_java_lines() {
        assert_eq!(sign_lines("Hello\nworld", 90), ["Hello", "world", "", ""]);
        assert_eq!(sign_lines("a\n\nb\nc\nd\ne", 90), ["a", "", "b", "c"]);
        // 15 six-pixel letters fit in 90 pixels; the 16th wraps, taking its word along.
        assert_eq!(sign_lines("aaaaaaa bbbbbbbb", 90), ["aaaaaaa", "bbbbbbbb", "", ""]);
        assert_eq!(sign_lines("aaaaaaaaaaaaaaaab", 90), ["aaaaaaaaaaaaaaa", "ab", "", ""]);
    }

    #[test]
    fn java_sign_becomes_a_bedrock_actor() {
        let mut side = Compound::new();
        side.insert("messages", Tag::List(8, vec![Tag::String("Hi".into()), Tag::String("there".into()), Tag::String(String::new()), Tag::String(String::new())]));
        side.insert("color", Tag::String("red".into()));
        side.insert("has_glowing_text", Tag::Byte(1));
        let mut be = Compound::new();
        be.insert("front_text", Tag::Compound(side));
        be.insert("is_waxed", Tag::Byte(1));
        let a = bedrock_actor("sign", 1, 2, 3, Some(&be)).unwrap();
        assert_eq!(a.str("id"), Some("Sign"));
        let front = a.compound("FrontText").unwrap();
        assert_eq!(front.str("Text"), Some("Hi\nthere"));
        assert_eq!(front.int("SignTextColor"), Some(0xffb02e26u32 as i32 as i64));
        assert_eq!(front.int("IgnoreLighting"), Some(1));
        assert_eq!(a.compound("BackText").unwrap().str("Text"), Some(""));
        assert_eq!(a.int("IsWaxed"), Some(1));
        assert_eq!(bedrock_actor("hanging_sign", 0, 0, 0, None).unwrap().str("id"), Some("HangingSign"));
        assert!(bedrock_actor("chest", 0, 0, 0, None).is_none());
    }
}
