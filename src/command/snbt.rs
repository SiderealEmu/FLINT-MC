//! SNBT (stringified NBT), vanilla 26.x grammar (`SnbtGrammar`): numbers with suffixes,
//! underscores, hex and binary; single or double quoted strings with escapes; unquoted
//! strings; `true`/`false`; typed arrays; lists that mix types; `bool(..)` and `uuid(..)`.

use super::grammar::Grammar;
use super::reader::{CResult, CmdError, Reader};
use crate::nbt::{Compound, Tag};
use smallvec::SmallVec;

/// Parse one SNBT value at the reader.
pub fn parse_tag(r: &mut Reader) -> CResult<Tag> {
    Grammar::new(r).parse(Grammar::literal)
}

/// Data as nearly everybody writes it: strings without escapes, numbers without signs and
/// underscores, words, lists, `[I; ...]` and compounds. One look at each character is enough for
/// that. Whatever else there is, right or wrong, gives `None`, and the grammar reads it.
struct Plain<'a> {
    s: &'a [char],
    pos: usize,
}

impl Plain<'_> {
    /// The next character that is not white space, with the reader at it.
    #[inline]
    fn next(&mut self) -> Option<char> {
        while self.s.get(self.pos)?.is_whitespace() {
            self.pos += 1;
        }
        Some(self.s[self.pos])
    }

    fn value(&mut self, depth: u32) -> Option<Tag> {
        match self.next()? {
            _ if depth > 64 => None,
            '"' | '\'' => self.quoted().map(Tag::String),
            '{' => self.map(depth + 1),
            '[' => self.list(depth + 1),
            _ => self.bare(),
        }
    }

    fn quoted(&mut self) -> Option<String> {
        let (quote, text) = self.s[self.pos..].split_first()?;
        let len = text.iter().position(|c| c == quote || *c == '\\')?;
        self.pos += len + 2;
        (text[len] == *quote).then(|| text[..len].iter().collect())
    }

    fn word(&mut self) -> Option<String> {
        let rest = &self.s[self.pos..];
        let len = rest.iter().position(|c| !Reader::is_unquoted(*c)).unwrap_or(rest.len());
        self.pos += len;
        (len > 0).then(|| rest[..len].iter().collect())
    }

    /// A word or a number.
    fn bare(&mut self) -> Option<Tag> {
        let rest = &self.s[self.pos..];
        if rest.first().is_some_and(|c| starts_number(*c)) {
            // (Animations are nearly all numbers: no text is made of each.)
            let digits: SmallVec<[u8; 40]> = rest.iter().take_while(|c| Reader::is_unquoted(**c)).map(|c| *c as u8).collect();
            self.pos += digits.len();
            return if self.ends() { plain_number(std::str::from_utf8(&digits).ok()?) } else { None };
        }
        let word = self.word()?;
        if !self.ends() {
            return None;
        }
        Some(match &*word {
            w if w.eq_ignore_ascii_case("true") => Tag::Byte(1),
            w if w.eq_ignore_ascii_case("false") => Tag::Byte(0),
            _ => Tag::String(word),
        })
    }

    /// Whether the value that ends here is all there is of it.
    fn ends(&self) -> bool {
        // What stands behind white space can still belong to it (`1 e5`, `bool (1)`).
        let next = self.s[self.pos..].iter().find(|c| !c.is_whitespace());
        matches!(next, None | Some(',' | ']' | '}'))
    }

    /// Whether another one follows in a list or compound that `close` ends; goes past what says so.
    fn more(&mut self, close: char) -> Option<bool> {
        let c = self.next()?;
        self.pos += 1;
        if c == close || c == ',' { Some(c == ',') } else { None }
    }

    fn map(&mut self, depth: u32) -> Option<Tag> {
        self.pos += 1;
        // (Both are gathered here first: what is kept has the room it needs, no more.)
        let mut all: SmallVec<[(String, Tag); 8]> = SmallVec::new();
        loop {
            let key = match self.next()? {
                '}' => {
                    self.pos += 1;
                    break;
                }
                '"' | '\'' => self.quoted()?,
                _ => self.word()?,
            };
            if key.is_empty() || self.next()? != ':' {
                return None;
            }
            self.pos += 1;
            let v = self.value(depth)?;
            all.push((key, v));
            if !self.more('}')? {
                break;
            }
        }
        let twice = all.len() < 64 && (1..all.len()).any(|i| all[..i].iter().any(|(k, _)| *k == all[i].0));
        Some(Tag::Compound(if twice || all.len() >= 64 {
            let mut c = Compound::new();
            all.into_iter().for_each(|(k, v)| c.insert(k, v));
            c
        } else {
            Compound::of(exact(all))
        }))
    }

    fn list(&mut self, depth: u32) -> Option<Tag> {
        self.pos += 1;
        let kind = self.next()?;
        if matches!(kind, 'B' | 'L' | 'I') && self.s[self.pos + 1..].iter().find(|c| !c.is_whitespace()) == Some(&';') {
            return if kind == 'I' { self.ints() } else { None };
        }
        let mut all: SmallVec<[Tag; 16]> = SmallVec::new();
        loop {
            if self.next()? == ']' {
                self.pos += 1;
                break;
            }
            all.push(self.value(depth)?);
            if !self.more(']')? {
                break;
            }
        }
        Some(make_list(exact(all)))
    }

    fn ints(&mut self) -> Option<Tag> {
        self.pos += 1;
        self.next()?;
        self.pos += 1;
        let mut all = Vec::new();
        loop {
            self.next()?;
            let Some(Tag::Int(n)) = self.bare() else { return None };
            all.push(n);
            if !self.more(']')? {
                return Some(Tag::IntArray(all));
            }
        }
    }
}

/// The same in a `Vec` without room to spare.
fn exact<A: smallvec::Array>(all: SmallVec<A>) -> Vec<A::Item> {
    let mut v = all.into_vec();
    v.shrink_to_fit();
    v
}

/// `12`, `-3b`, `4L`, `1.5` or `.5f`.
fn plain_number(text: &str) -> Option<Tag> {
    let kind = text.bytes().next_back().filter(u8::is_ascii_alphabetic).map_or(0, |c| c.to_ascii_lowercase());
    let n = &text[..text.len() - (kind != 0) as usize];
    let (whole, fraction) = match n.strip_prefix('-').unwrap_or(n).split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (n.strip_prefix('-').unwrap_or(n), None),
    };
    let digits = |s: &str| s.bytes().all(|c| c.is_ascii_digit());
    if !digits(whole) || fraction.is_some_and(|f| f.is_empty() || !digits(f)) || fraction.is_none() && whole.is_empty() {
        return None;
    }
    if fraction.is_none() && !matches!(kind, b'f' | b'd') {
        if whole.len() > 1 && whole.starts_with('0') {
            return None;
        }
        return match kind {
            0 | b'i' => n.parse().ok().map(Tag::Int),
            b'b' => n.parse().ok().map(Tag::Byte),
            b's' => n.parse().ok().map(Tag::Short),
            b'l' => n.parse().ok().map(Tag::Long),
            _ => None,
        };
    }
    match kind {
        b'f' => n.parse().ok().filter(|v: &f32| v.is_finite()).map(Tag::Float),
        0 | b'd' => n.parse().ok().filter(|v: &f64| v.is_finite()).map(Tag::Double),
        _ => None,
    }
}

/// Parse a compound (`{...}`).
pub fn parse_compound(r: &mut Reader) -> CResult<Compound> {
    match parse_tag(r)? {
        Tag::Compound(c) => Ok(c),
        _ => Err(CmdError::key("argument.nbt.expected.compound").at(r)),
    }
}

/// Parse a whole string as SNBT.
pub fn parse_str(s: &str) -> CResult<Tag> {
    let mut r = Reader::new(s);
    let v = parse_tag(&mut r)?;
    r.skip_ws();
    if r.can_read() {
        return Err(CmdError::key("argument.nbt.trailing").at(&r));
    }
    Ok(v)
}

/// The deepest nesting that is read, so that nobody can use up the stack.
const MAX_DEPTH: u32 = 512;

/// `IntegerLiteral`: the digits as typed, with what stood around them.
struct Whole {
    minus: bool,
    radix: u32,
    digits: String,
    /// `u` or `s` before the kind, then the kind (`b`, `s`, `i`, `l`).
    unsigned: Option<bool>,
    kind: Option<char>,
}

/// The rules of `SnbtGrammar`.
impl Grammar<'_> {
    fn literal(&mut self) -> Option<Tag> {
        let start = self.r.pos;
        if self.quiet && self.depth == 0 {
            let mut plain = Plain { s: &self.r.s, pos: start };
            if let Some(v) = plain.value(0) {
                self.r.pos = plain.pos;
                return Some(v);
            }
        }
        self.r.skip_ws();
        let next = self.r.peek_at(0);
        self.r.pos = start;
        if self.depth >= MAX_DEPTH {
            return self.fail("snbt.parser.too_deep");
        }
        self.depth += 1;
        let v = match next {
            Some('"' | '\'') => self.quoted().map(Tag::String),
            Some('{') => self.map(),
            Some('[') => self.list(),
            Some(c) if starts_number(c) => match self.attempt(Self::float) {
                Some(v) => Some(v),
                None => match self.attempt(Self::whole) {
                    Some(n) => self.number(&n, n.kind.unwrap_or('i')),
                    None => self.word(),
                },
            },
            _ => self.word(),
        };
        self.depth -= 1;
        v
    }

    fn sign(&mut self) -> bool {
        self.one_of(&["+", "-"]) == Some('-')
    }

    /// `NumberRunParseRule`
    fn digits(&mut self, radix: u32) -> Option<String> {
        self.r.skip_ws();
        let len = (0..).take_while(|i| self.r.peek_at(*i).is_some_and(|c| c == '_' || c.is_digit(radix))).count();
        let run = self.r.slice(self.r.pos, self.r.pos + len);
        if run.is_empty() {
            return self.fail(match radix {
                2 => "snbt.parser.expected_binary_numeral",
                10 => "snbt.parser.expected_decimal_numeral",
                _ => "snbt.parser.expected_hex_numeral",
            });
        }
        if run.starts_with('_') || run.ends_with('_') {
            return self.fail("snbt.parser.underscore_not_allowed");
        }
        self.r.pos += len;
        Some(run)
    }

    fn whole(&mut self) -> Option<Whole> {
        let minus = self.sign();
        let (radix, digits) = if self.attempt(|p| p.one("0")).is_some() {
            if self.attempt(|p| p.one("xX")).is_some() {
                (16, self.digits(16)?)
            } else if let Some(d) = self.attempt(|p| p.one("bB").and_then(|_| p.digits(2))) {
                (2, d)
            } else if self.attempt(|p| p.digits(10).map(|_| p.fail::<()>("snbt.parser.leading_zero_not_allowed"))).is_some() {
                return None;
            } else {
                (10, "0".into())
            }
        } else {
            (10, self.digits(10)?)
        };
        const KINDS: [&str; 4] = ["bB", "sS", "iI", "lL"];
        let signed = |sign: &'static str, p: &mut Self| p.attempt(|p| p.one(sign).and_then(|_| p.one_of(&KINDS)));
        let (unsigned, kind) = if let Some(k) = signed("uU", self) {
            (Some(true), Some(k))
        } else if let Some(k) = signed("sS", self) {
            (Some(false), Some(k))
        } else {
            (None, self.one_of(&KINDS))
        };
        Some(Whole { minus, radix, digits, unsigned, kind: kind.map(|k| k.to_ascii_lowercase()) })
    }

    /// `IntegerLiteral.create`
    fn number(&mut self, n: &Whole, kind: char) -> Option<Tag> {
        let unsigned = n.unsigned.unwrap_or(n.radix != 10);
        if unsigned && n.minus {
            return self.fail("snbt.parser.expected_non_negative_number");
        }
        let text = format!("{}{}", if n.minus { "-" } else { "" }, n.digits.replace('_', ""));
        // A number too long for this is too big for anything.
        let v = i128::from_str_radix(&text, n.radix).unwrap_or(i128::MAX);
        let (bits, small) = match kind {
            'b' => (8, true),
            's' => (16, true),
            'i' => (32, false),
            _ => (64, false),
        };
        let fits = if unsigned { v >> bits == 0 } else { (-(1i128 << (bits - 1))..1i128 << (bits - 1)).contains(&v) };
        if !fits {
            // The messages of Java's and Guava's number readers.
            let radix = if n.radix == 10 { String::new() } else { format!(" under radix {}", n.radix) };
            let unread = format!("For input string: \"{text}\"{radix}");
            return self.fail_with(
                "snbt.parser.number_parse_failure",
                match (small, unsigned) {
                    (true, _) if i32::try_from(v).is_err() => unread,
                    (true, false) => format!("Value out of range. Value:\"{text}\" Radix:{}", n.radix),
                    (true, true) => format!("out of range: {v}"),
                    (false, true) if bits == 64 => format!("String value {text} exceeds range of unsigned long."),
                    (false, true) => format!("String value {text} exceeds range of unsigned int."),
                    _ => unread,
                },
            );
        }
        Some(match kind {
            'b' => Tag::Byte(v as i8),
            's' => Tag::Short(v as i16),
            'i' => Tag::Int(v as i32),
            _ => Tag::Long(v as i64),
        })
    }

    fn float(&mut self) -> Option<Tag> {
        let minus = self.sign();
        let (whole, fraction, exponent, kind) = self.float_parts()?;
        let mut text = String::from(if minus { "-" } else { "" });
        text += &whole.unwrap_or_default();
        if let Some(f) = fraction {
            text += &format!(".{f}");
        }
        if let Some(e) = exponent {
            text += &format!("e{e}");
        }
        let text = text.replace('_', "");
        let v = match kind {
            Some('f') => text.parse().ok().filter(|v: &f32| v.is_finite()).map(Tag::Float),
            _ => text.parse().ok().filter(|v: &f64| v.is_finite()).map(Tag::Double),
        };
        if v.is_none() { self.fail("snbt.parser.infinity_not_allowed") } else { v }
    }

    /// `12.5e3f`, `.5`, `1e3` or `1f`: the whole part, the fraction, the exponent and the kind.
    #[allow(clippy::type_complexity)]
    fn float_parts(&mut self) -> Option<(Option<String>, Option<String>, Option<String>, Option<char>)> {
        let start = self.r.pos;
        if let Some(whole) = self.attempt(|p| p.digits(10).filter(|_| p.one(".").is_some())) {
            return Some((Some(whole), self.attempt(|p| p.digits(10)), self.exponent(), self.float_kind()));
        }
        if self.attempt(|p| p.one(".")).is_some() {
            return Some((None, Some(self.digits(10)?), self.exponent(), self.float_kind()));
        }
        self.r.pos = start;
        let whole = self.digits(10)?;
        let exponent = self.exponent();
        let kind = self.float_kind();
        (exponent.is_some() || kind.is_some()).then_some((Some(whole), None, exponent, kind))
    }

    fn exponent(&mut self) -> Option<String> {
        self.attempt(|p| {
            p.one("eE")?;
            let minus = p.sign();
            Some(format!("{}{}", if minus { "-" } else { "" }, p.digits(10)?))
        })
    }

    fn float_kind(&mut self) -> Option<char> {
        self.one_of(&["fF", "dD"]).map(|c| c.to_ascii_lowercase())
    }

    fn quoted(&mut self) -> Option<String> {
        let quote = self.one_of(&["\"", "'"])?;
        let mut out: Vec<u16> = Vec::new();
        let mut unit = [0; 2];
        loop {
            let len = (0..).take_while(|i| self.r.peek_at(*i).is_some_and(|c| !matches!(c, '"' | '\'' | '\\'))).count();
            if len > 0 {
                out.extend(self.r.slice(self.r.pos, self.r.pos + len).encode_utf16());
                self.r.pos += len;
                continue;
            }
            self.complain(self.r.pos, CmdError::key("snbt.parser.invalid_string_contents"));
            if self.attempt(|p| p.one("\\").and_then(|_| p.escape(&mut out))).is_some() {
                continue;
            }
            // The other kind of quote is a character like any other.
            let other = if quote == '"' { "'" } else { "\"" };
            match self.attempt(|p| p.one(other)) {
                Some(c) => out.extend_from_slice(c.encode_utf16(&mut unit)),
                None => break,
            }
        }
        self.one(&quote.to_string())?;
        Some(String::from_utf16_lossy(&out))
    }

    /// What stands after a backslash.
    fn escape(&mut self, out: &mut Vec<u16>) -> Option<()> {
        let code = match self.one_of(&["b", "s", "t", "n", "f", "r", "\\", "'", "\"", "x", "u", "U", "N"])? {
            'b' => 8,
            's' => 32,
            't' => 9,
            'n' => 10,
            'f' => 12,
            'r' => 13,
            c @ ('x' | 'u' | 'U') => {
                let len = match c {
                    'x' => 2,
                    'u' => 4,
                    _ => 8,
                };
                let hex = self.r.slice(self.r.pos, self.r.pos + len);
                if hex.len() != len || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
                    return self.fail_with("snbt.parser.expected_hex_escape", len.to_string());
                }
                self.r.pos += len;
                let code = u32::from_str_radix(&hex, 16).unwrap_or(0);
                if code > 0x10ffff {
                    return self.fail_with("snbt.parser.invalid_codepoint", format!("U+{code:08X}"));
                }
                code
            }
            'N' => {
                self.one("{")?;
                let len = (0..).take_while(|i| self.r.peek_at(*i).is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | ' '))).count();
                if len == 0 {
                    return self.fail("snbt.parser.invalid_character_name");
                }
                let name = self.r.slice(self.r.pos, self.r.pos + len);
                self.r.pos += len;
                self.one("}")?;
                match character(&name.trim().to_ascii_uppercase()) {
                    Some(c) => c as u32,
                    None => return self.fail("snbt.parser.invalid_character_name"),
                }
            }
            c => c as u32,
        };
        match char::from_u32(code) {
            Some(c) => out.extend_from_slice(c.encode_utf16(&mut [0; 2])),
            // Half of a character written in two parts.
            None => out.push(code as u16),
        }
        Some(())
    }

    fn unquoted(&mut self) -> Option<String> {
        self.r.skip_ws();
        let word = self.r.read_unquoted();
        if word.is_empty() { self.fail("snbt.parser.expected_unquoted_string") } else { Some(word) }
    }

    /// `unquoted_string_or_builtin`
    fn word(&mut self) -> Option<Tag> {
        let word = self.unquoted()?;
        // Arguments without an end count as well, only what comes next is then read again.
        let mut args = None;
        self.attempt(|p| {
            p.one("(")?;
            args = Some(p.separated(Self::literal));
            p.one(")")
        });
        if word.starts_with(starts_number) {
            return self.fail("snbt.parser.invalid_unquoted_start");
        }
        let Some(args) = args else {
            return Some(match &*word {
                w if w.eq_ignore_ascii_case("true") => Tag::Byte(1),
                w if w.eq_ignore_ascii_case("false") => Tag::Byte(0),
                _ => Tag::String(word),
            });
        };
        match (&*word, &args[..]) {
            ("bool", [v]) => match v.as_f64() {
                Some(n) => Some(Tag::Byte((n != 0.0) as i8)),
                None => self.fail("snbt.parser.expected_number_or_boolean"),
            },
            ("uuid", [v]) => match v.as_str().and_then(|s| java_uuid(s).ok()) {
                Some(id) => Some(uuid_tag(&id)),
                None => self.fail("snbt.parser.expected_string_uuid"),
            },
            _ => self.fail_with("snbt.parser.no_such_operation", format!("{word}/{}", args.len())),
        }
    }

    fn map(&mut self) -> Option<Tag> {
        self.one("{")?;
        let entries = self.separated(|p| {
            let key = match p.attempt(Self::quoted) {
                Some(k) => k,
                None => p.unquoted()?,
            };
            p.one(":")?;
            let v = p.literal()?;
            if key.is_empty() { p.fail("snbt.parser.empty_key") } else { Some((key, v)) }
        });
        self.one("}")?;
        let mut c = Compound::new();
        for (k, v) in entries {
            c.insert(k, v);
        }
        Some(Tag::Compound(c))
    }

    fn list(&mut self) -> Option<Tag> {
        self.one("[")?;
        let array = self.attempt(|p| {
            let kind = p.one_of(&["B", "L", "I"])?;
            p.one(";")?;
            Some((kind, p.separated(Self::whole)))
        });
        let Some((kind, numbers)) = array else {
            let items = self.separated(Self::literal);
            self.one("]")?;
            return Some(make_list(items));
        };
        self.one("]")?;
        let mut all: Vec<i64> = Vec::new();
        for n in &numbers {
            let is = n.kind.unwrap_or(kind.to_ascii_lowercase());
            if is != kind.to_ascii_lowercase() && !(kind != 'B' && matches!(is, 'b' | 's')) && !(kind == 'L' && is == 'i') {
                return self.fail("snbt.parser.invalid_array_element_type");
            }
            all.push(self.number(n, is)?.as_i64().unwrap_or(0));
        }
        Some(match kind {
            'B' => Tag::ByteArray(all.into_iter().map(|v| v as u8).collect()),
            'I' => Tag::IntArray(all.into_iter().map(|v| v as i32).collect()),
            _ => Tag::LongArray(all),
        })
    }
}

/// Java's names for control characters, from the number in front on. (An empty one: its name has
/// parentheses, which cannot be typed.)
const CONTROLS: [(char, &str); 3] = [
    (
        '\0',
        "NULL,START OF HEADING,START OF TEXT,END OF TEXT,END OF TRANSMISSION,ENQUIRY,ACKNOWLEDGE,BEL,BACKSPACE,\
         CHARACTER TABULATION,,LINE TABULATION,,,SHIFT OUT,SHIFT IN,DATA LINK ESCAPE,DEVICE CONTROL ONE,\
         DEVICE CONTROL TWO,DEVICE CONTROL THREE,DEVICE CONTROL FOUR,NEGATIVE ACKNOWLEDGE,SYNCHRONOUS IDLE,\
         END OF TRANSMISSION BLOCK,CANCEL,END OF MEDIUM,SUBSTITUTE,ESCAPE,INFORMATION SEPARATOR FOUR,\
         INFORMATION SEPARATOR THREE,INFORMATION SEPARATOR TWO,INFORMATION SEPARATOR ONE",
    ),
    ('\x7f', "DELETE,PADDING CHARACTER,HIGH OCTET PRESET,BREAK PERMITTED HERE,NO BREAK HERE,LATIN 1 SUPPLEMENT 84"),
    (
        '\u{86}',
        "START OF SELECTED AREA,END OF SELECTED AREA,CHARACTER TABULATION SET,\
         CHARACTER TABULATION WITH JUSTIFICATION,LINE TABULATION SET,PARTIAL LINE FORWARD,PARTIAL LINE BACKWARD,\
         REVERSE LINE FEED,SINGLE SHIFT TWO,SINGLE SHIFT THREE,DEVICE CONTROL STRING,PRIVATE USE ONE,\
         PRIVATE USE TWO,SET TRANSMIT STATE,CANCEL CHARACTER,MESSAGE WAITING,START OF GUARDED AREA,\
         END OF GUARDED AREA,START OF STRING,SINGLE GRAPHIC CHARACTER INTRODUCER,SINGLE CHARACTER INTRODUCER,\
         CONTROL SEQUENCE INTRODUCER,STRING TERMINATOR,OPERATING SYSTEM COMMAND,PRIVACY MESSAGE,\
         APPLICATION PROGRAM COMMAND",
    ),
];

/// `Character.codePointOf`: by its Unicode name, or for those named after their number by their
/// block and number.
fn character(name: &str) -> Option<char> {
    if let Some((_, c)) = CONTROLS.iter().flat_map(|(first, names)| names.split(',').zip(*first..)).find(|(n, _)| *n == name) {
        return Some(c);
    }
    if let Some(c) = unicode_names2::character(name).filter(|c| unicode_names2::name(*c).is_some_and(|n| n.to_string() == name)) {
        return Some(c).filter(|_| !name.starts_with("CJK UNIFIED IDEOGRAPH-") && !name.starts_with("HANGUL SYLLABLE "));
    }
    let (block, number) = name.rsplit_once(' ')?;
    let c = char::from_u32(u32::from_str_radix(number, 16).ok()?)?;
    let blocks = [("CJK UNIFIED IDEOGRAPHS EXTENSION A", '\u{3400}'..='\u{4dbf}'), ("CJK UNIFIED IDEOGRAPHS", '\u{4e00}'..='\u{9fff}'), ("HANGUL SYLLABLES", '\u{ac00}'..='\u{d7a3}')];
    blocks.iter().any(|(b, range)| *b == block && range.contains(&c)).then_some(c)
}

fn starts_number(c: char) -> bool {
    matches!(c, '+' | '-' | '.' | '0'..='9')
}

/// `UUID.fromString`, which takes parts with fewer digits (`1-1-1-1-1`), and what it says of
/// anything else.
pub fn java_uuid(s: &str) -> Result<uuid::Uuid, String> {
    if s.encode_utf16().count() > 36 {
        return Err("UUID string too large".into());
    }
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() != 5 || parts[0].is_empty() {
        return Err(format!("Invalid UUID string: {s}"));
    }
    let mut n = [0; 5];
    for (n, part) in n.iter_mut().zip(parts) {
        *n = java_hex(part)?;
    }
    let [a, b, c, d, e] = n;
    let high = (a & 0xffff_ffff) << 32 | (b & 0xffff) << 16 | c & 0xffff;
    let low = (d & 0xffff) << 48 | e & 0xffff_ffff_ffff;
    Ok(uuid::Uuid::from_u64_pair(high, low))
}

/// `Long.parseLong` with base 16, for text without a minus.
fn java_hex(s: &str) -> Result<u64, String> {
    if s.is_empty() {
        return Err("For input string: \"\" under radix 16".into());
    }
    let digits = s.strip_prefix('+').unwrap_or(s);
    let wrong = |at: usize| format!("Error at index {at} in: \"{s}\"");
    let mut n = 0u64;
    for (i, c) in digits.chars().enumerate() {
        let next = c.to_digit(16).and_then(|d| n.checked_mul(16)?.checked_add(d as u64)).filter(|&n| n <= i64::MAX as u64);
        n = next.ok_or_else(|| wrong(i + s.len() - digits.len()))?;
    }
    if digits.is_empty() { Err(wrong(1)) } else { Ok(n) }
}

/// A UUID as vanilla stores it: four ints, most significant first.
pub fn uuid_tag(u: &uuid::Uuid) -> Tag {
    let b = u.as_bytes();
    Tag::IntArray((0..4).map(|i| i32::from_be_bytes(b[i * 4..i * 4 + 4].try_into().unwrap())).collect())
}

/// A list, of one kind of things or several (only when written to a file or a client are those
/// wrapped, `nbt::put_payload`).
pub fn make_list(items: Vec<Tag>) -> Tag {
    let id = items.first().map_or(0, Tag::id);
    Tag::List(if items.iter().all(|i| i.id() == id) { id } else { 10 }, items)
}

/// Vanilla's SNBT text for a tag (`Tag.toString`, `StringTagVisitor`), as messages and macros
/// have it. `/data get` has its own.
pub fn to_snbt(t: &Tag) -> String {
    let mut s = String::new();
    write(t, &mut s);
    s
}

/// `StringTag.quoteAndEscape`
pub fn quote_and_escape(s: &str) -> String {
    // The first quotation mark in the text decides which kind goes around it.
    let q = if s.find(['"', '\'']).is_some_and(|i| s[i..].starts_with('"')) { '\'' } else { '"' };
    let mut out = String::from(q);
    for c in s.chars() {
        match c {
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if c < ' ' => out.push_str(&format!("\\x{:02X}", c as u32)),
            c if c == q || c == '\\' => out.extend(['\\', c]),
            c => out.push(c),
        }
    }
    out.push(q);
    out
}

fn write(t: &Tag, out: &mut String) {
    match t {
        Tag::Byte(v) => out.push_str(&format!("{v}b")),
        Tag::Short(v) => out.push_str(&format!("{v}s")),
        Tag::Int(v) => out.push_str(&v.to_string()),
        Tag::Long(v) => out.push_str(&format!("{v}L")),
        Tag::Float(v) => out.push_str(&format!("{}f", java_float(tag_zero(*v as f64), true))),
        Tag::Double(v) => out.push_str(&format!("{}d", java_float(tag_zero(*v), false))),
        Tag::String(s) => out.push_str(&quote_and_escape(s)),
        Tag::ByteArray(v) => {
            out.push_str("[B;");
            out.push_str(&v.iter().map(|x| format!("{}B", *x as i8)).collect::<Vec<_>>().join(","));
            out.push(']');
        }
        Tag::IntArray(v) => {
            out.push_str("[I;");
            out.push_str(&v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
            out.push(']');
        }
        Tag::LongArray(v) => {
            out.push_str("[L;");
            out.push_str(&v.iter().map(|x| format!("{x}L")).collect::<Vec<_>>().join(","));
            out.push(']');
        }
        Tag::List(_, v) => {
            out.push('[');
            for (i, e) in v.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(e, out);
            }
            out.push(']');
        }
        Tag::Compound(c) => {
            out.push('{');
            let mut entries: Vec<&(_, Tag)> = c.0.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            for (i, (k, v)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                let plain = k.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '.' | '_')) && k.chars().all(Reader::is_unquoted);
                if plain && !k.eq_ignore_ascii_case("true") && !k.eq_ignore_ascii_case("false") {
                    out.push_str(k);
                } else {
                    out.push_str(&quote_and_escape(k));
                }
                out.push(':');
                write(v, out);
            }
            out.push('}');
        }
    }
}

/// A float or double as an NBT tag holds it: vanilla's `FloatTag.valueOf` and
/// `DoubleTag.valueOf` hand out one shared zero tag for both zeros, so a tag never shows
/// `-0.0`.
pub fn tag_zero(v: f64) -> f64 {
    if v == 0.0 { 0.0 } else { v }
}

/// Java's `Float.toString` / `Double.toString` for ordinary values.
pub fn java_float(v: f64, single: bool) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    let a = v.abs();
    let digits = shortest(v, single);
    if v != 0.0 && !(1e-3..1e7).contains(&a) {
        // Java switches to "computerized scientific notation": 1.0E7, 1.5E-4.
        let e = digits;
        let (m, x) = e.split_once('e').unwrap_or((&e, "0"));
        let m = if m.contains('.') { m.to_string() } else { format!("{m}.0") };
        return format!("{m}E{x}");
    }
    // (Java's digits are Rust's but for the last one of a tie.)
    let s = match digits.split_once('e') {
        Some((m, x)) => plain_digits(m, x.parse().unwrap_or(0)),
        None => digits,
    };
    if s.contains('.') { s } else { format!("{s}.0") }
}

/// Java's `String.format("%.Nf", v)`. It rounds the fewest digits that tell the number (those
/// Java writes), a half always up, and fills with zeros what comes before the point; Rust
/// rounds the number itself: 0.125 is 0.13 and not 0.12, 1.005 is 1.01, 2^63 is
/// 9223372036854776000.00.
pub fn java_fixed(v: f64, places: usize) -> String {
    if !v.is_finite() {
        return java_float(v, false);
    }
    let shown = shortest(v.abs(), false);
    let (m, x) = shown.split_once('e').unwrap_or((&shown, "0"));
    let mut digits: Vec<u8> = m.bytes().filter(u8::is_ascii_digit).collect();
    // How many digits stand before the point, and how many are kept.
    let whole = x.parse::<i32>().unwrap_or(0) + 1;
    let keep = whole + places as i32;
    let up = keep >= 0 && digits.get(keep as usize).is_some_and(|&d| d >= b'5');
    digits.resize(keep.max(0) as usize, b'0');
    // (At least one digit before the point.)
    digits.splice(0..0, std::iter::repeat_n(b'0', (places as i32 + 1 - digits.len() as i32).max(0) as usize));
    if up {
        match digits.iter().rposition(|&d| d != b'9') {
            Some(i) => {
                digits[i] += 1;
                digits[i + 1..].fill(b'0');
            }
            None => {
                digits.fill(b'0');
                digits.insert(0, b'1');
            }
        }
    }
    let mut out: String = digits.into_iter().map(char::from).collect();
    if places > 0 {
        out.insert(out.len() - places, '.');
    }
    if v.is_sign_negative() { format!("-{out}") } else { out }
}

/// The fewest digits that tell a number from its neighbours, as `1.25e3`. Rust has the same
/// ones but for two cases: halfway between two such numbers Java takes the even one
/// (292808.125 as a float is 292808.12), Rust the higher; and Java looks for two digits
/// where one would do (the smallest double is 4.9E-324).
fn shortest(v: f64, single: bool) -> String {
    let e = if single { format!("{:e}", v as f32) } else { format!("{v:e}") };
    let same = |s: &str| if single { s.parse::<f32>().is_ok_and(|l| l == v as f32) } else { s.parse::<f64>().is_ok_and(|l| l == v) };
    let Some((m, x)) = e.split_once('e') else { return e };
    let n = m.bytes().filter(u8::is_ascii_digit).count();
    if n == 1 {
        let two = format!("{v:.1e}");
        return if same(&two) && !two.contains(".0e") { two } else { e };
    }
    if m.ends_with(['1', '3', '5', '7', '9']) {
        let exact = format!("{v:.*e}", n + 40);
        let digits: String = exact.split('e').next().unwrap_or("").chars().filter(char::is_ascii_digit).collect();
        if digits[n..].trim_end_matches('0') == "5" {
            let lower = format!("{}{}e{x}", &m[..m.len() - 1], (m.as_bytes()[m.len() - 1] - 1) as char);
            if same(&lower) {
                return lower;
            }
        }
    }
    e
}

/// `1.25e3` as `1250`.
fn plain_digits(m: &str, x: i32) -> String {
    let (sign, m) = m.strip_prefix('-').map_or(("", m), |m| ("-", m));
    let digits: String = m.chars().filter(char::is_ascii_digit).collect();
    let point = x + 1;
    if point <= 0 {
        return format!("{sign}0.{}{digits}", "0".repeat(-point as usize));
    }
    let point = point as usize;
    if digits.len() <= point { format!("{sign}{digits}{}", "0".repeat(point - digits.len())) } else { format!("{sign}{}.{}", &digits[..point], &digits[point..]) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_with_so_many_places_are_javas() {
        for (v, places, says) in [
            (60.5, 0, "61"), (50.5, 0, "51"), (50.4, 0, "50"), (59999968.0, 0, "59999968"), (0.5, 0, "1"), (0.4, 0, "0"), (9.5, 0, "10"),
            (0.125, 2, "0.13"), (-0.125, 2, "-0.13"), (9.995, 2, "10.00"), (2.0, 2, "2.00"), (0.05, 1, "0.1"), (1.005, 2, "1.01"),
            (0.0, 2, "0.00"), (-0.0, 2, "-0.00"), (0.004, 2, "0.00"), (0.005, 2, "0.01"), (0.0004, 2, "0.00"), (-1.0e-9, 2, "-0.00"),
            (20.25, 1, "20.3"), (3.1234565, 6, "3.123457"), (1.0e7, 1, "10000000.0"), (123.456, 6, "123.456000"),
            (9223372036854775808.0, 2, "9223372036854776000.00"), (4.0e38, 2, "400000000000000000000000000000000000000.00"),
            (f64::INFINITY, 2, "Infinity"), (f64::NEG_INFINITY, 2, "-Infinity"), (f64::NAN, 2, "NaN"),
        ] {
            assert_eq!(java_fixed(v, places), says, "{v:?} with {places}");
        }
        // For most numbers it is what Rust says, but not where the digits end in a tie. (What
        // Java says of these 2000 numbers.)
        let numbers = (0..2000).map(|i| i as f64 * 1.0123 + 0.001);
        let others: Vec<String> = numbers.filter(|v| java_fixed(*v, 2) != format!("{v:.2}")).map(|v| format!("{v} {}", java_fixed(v, 2))).collect();
        assert_eq!(others, [
            "80.985 80.99", "283.445 283.45", "485.905 485.91", "587.135 587.14", "992.055 992.06", "1295.745 1295.75", "1396.975 1396.98",
            "1498.205 1498.21", "1599.435 1599.44", "1700.665 1700.67", "1801.895 1801.90", "1903.125 1903.13",
        ]);
    }
    #[test]
    fn parses() {
        let t = parse_str("{a:1b,b:'x\\'y',c:[1,2],d:[I;1,2],e:1.5f,f:true,g:0x10,h:1_000L,i:-2.5e1,j:[1,\"a\"],k:uuid(\"dd12be42-52a9-4a91-a8a1-11c01849e498\")}").unwrap();
        let Tag::Compound(c) = t else { panic!() };
        assert_eq!(c.get("a"), Some(&Tag::Byte(1)));
        assert_eq!(c.get("b"), Some(&Tag::String("x'y".into())));
        assert_eq!(c.get("c"), Some(&Tag::List(3, vec![Tag::Int(1), Tag::Int(2)])));
        assert_eq!(c.get("d"), Some(&Tag::IntArray(vec![1, 2])));
        assert_eq!(c.get("e"), Some(&Tag::Float(1.5)));
        assert_eq!(c.get("f"), Some(&Tag::Byte(1)));
        assert_eq!(c.get("g"), Some(&Tag::Int(16)));
        assert_eq!(c.get("h"), Some(&Tag::Long(1000)));
        assert_eq!(c.get("i"), Some(&Tag::Double(-25.0)));
        assert!(matches!(c.get("j"), Some(Tag::List(10, _))));
        assert!(matches!(c.get("k"), Some(Tag::IntArray(v)) if v.len() == 4));
        assert_eq!(to_snbt(&parse_str("{a:1b,b:\"x\",l:[1.0d]}").unwrap()), "{a:1b,b:\"x\",l:[1.0d]}");
        assert!(parse_str("{a:}").is_err());
        assert_eq!(parse_str("255ub").unwrap(), Tag::Byte(-1));
        assert!(parse_str("300b").is_err());
        assert_eq!(parse_str("'\\ud83d\\ude00 \\N{Snowman}\\x41'").unwrap(), Tag::String("😀 ☃A".into()));
        assert_eq!(parse_str("[1,\"a\"]").map(|t| to_snbt(&t)).unwrap(), "[1,\"a\"]");
        assert_eq!(to_snbt(&parse_str("{\"true\":1,b:'\"',a:\"\\n\"}").unwrap()), "{a:\"\\n\",b:'\"',\"true\":1}");
    }

    /// `Plain` reads what the grammar reads, as far, or leaves it alone.
    #[test]
    fn plain_data_is_read_as_the_grammar_does() {
        const BITS: &[&str] = &[
            "{", "}", "[", "]", ",", ":", ";", " ", "\t", "(", ")", "a", "b", "id", "true", "False", "bool", "uuid", "I", "B", "L", "I;", "[I;", "1", "0", "-1", "12b", "-0b", "0b1", "07", "7s", "1ss",
            "3L", "4i", "2147483648", "300b", "1.5", ".5", "-.5f", "5.", "1.0d", "1e3", "1_0", "+4", "-", ".", "2f", "09f", "1.5.2", "\"", "'", "\"x y\"", "'it\"s'", "\"\\n\"", "\"\"", "a:", "b:1", "{a:1}", "é", "\"é\"",
            "x.y", "-x", "1d", "e5", "\u{a0}",
        ];
        let (mut read, mut left) = (0, 0);
        for round in 0..60_000u64 {
            let mut dice = fastrand::Rng::with_seed(round);
            // Half of it is data with something put in or taken out, half is anything.
            let mut parts: Vec<&str> = if dice.bool() { vec!["{", "a", ":", "[", "1", ",", "2.5f", "]", ",", "\"b c\"", ":", "{", "id", ":", "x", "}", "}"] } else { Vec::new() };
            for _ in 0..dice.usize(1..5) {
                let (at, new) = (dice.usize(0..=parts.len()), dice.choice(BITS).unwrap());
                if at < parts.len() && dice.bool() { parts[at] = new } else { parts.insert(at, new) }
            }
            let text = parts.concat();
            let r = Reader::new(&text);
            let mut plain = Plain { s: &r.s, pos: 0 };
            let Some(v) = plain.value(0) else {
                left += 1;
                continue;
            };
            read += 1;
            let mut full = Reader::new(&text);
            let mut g = Grammar::new(&mut full);
            g.quiet = false;
            let want = g.literal();
            assert_eq!(want.as_ref().map(to_snbt), Some(to_snbt(&v)), "{text}");
            assert_eq!(want, Some(v), "{text}");
            assert_eq!(full.pos, plain.pos, "{text}");
        }
        assert!(read > 5_000 && left > 5_000, "{read} read, {left} left");
    }

    /// What Java 25 prints.
    #[test]
    fn numbers_as_java_prints_them() {
        for (v, want) in [(292808.125f32, "292808.12"), (1077714.25, "1077714.2"), (0.1, "0.1"), (5.0, "5.0"), (-1000.0, "-1000.0"), (2.0e7, "2.0E7"), (1.4e-45, "1.4E-45"), (0.0, "0.0"), (-0.0, "-0.0"), (0.001, "0.001"), (9999999.0, "9999999.0")] {
            assert_eq!(java_float(v as f64, true), want);
        }
        for (v, want) in [(4.9e-324f64, "4.9E-324"), (2.0e-3, "0.002"), (0.1, "0.1"), (1.0e23, "1.0E23"), (123456.789, "123456.789"), (1.5e-4, "1.5E-4"), (100.0, "100.0")] {
            assert_eq!(java_float(v, false), want);
        }
        // `java F.java` lists of bits and what Java makes of them, if there are any.
        for l in std::env::var("JAVA_FLOATS").ok().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default().lines() {
            let (bits, want) = l.split_once(' ').unwrap();
            let got = match bits.strip_prefix('d') {
                Some(b) => java_float(f64::from_bits(b.parse::<i64>().unwrap() as u64), false),
                None => java_float(f32::from_bits(bits.parse::<i32>().unwrap() as u32) as f64, true),
            };
            assert_eq!(got, want, "{l}");
        }
    }

    /// Messages as a vanilla server gives them (tools/parity/item_components.py --snbt).
    #[test]
    fn mistakes_are_told_as_vanilla_does() {
        for (text, want) in [
            ("{", "Expected literal \" at position 1: {<--[HERE]"),
            ("[", "Expected literal B at position 1: [<--[HERE]"),
            ("{a:", "Expected a valid unquoted string at position 3: {a:<--[HERE]"),
            ("{a:1 b:2}", "Expected literal , at position 6: {a:1 b<--[HERE]"),
            ("007", "Expected literal . at position 3: 007<--[HERE]"),
            ("300b", "Failed to parse number 'Value out of range. Value:\"300\" Radix:10' at position 4: 300b<--[HERE]"),
        ] {
            assert_eq!(parse_str(text).unwrap_err().message(), want, "{text}");
        }
        for (name, want) in [("null", '\0'), ("BEL", '\x07'), ("DELETE", '\x7f'), ("Latin 1 Supplement 84", '\u{84}'), ("ESCAPE", '\x1b'), ("STRING TERMINATOR", '\u{9c}'), ("SNOWMAN", '☃')] {
            assert_eq!(parse_str(&format!("'\\N{{{name}}}'")).unwrap(), Tag::String(want.into()), "{name}");
        }
    }
}
