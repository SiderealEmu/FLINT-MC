//! Brigadier's `StringReader` and `CommandSyntaxException`, with vanilla's messages.

use crate::text::Text;
use std::borrow::Cow;

/// A command error: the message, and where in the input it happened (if known).
#[derive(Clone, Debug, PartialEq)]
pub struct CmdError {
    msg: Msg,
    /// (That of the reader.)
    pub input: Option<std::sync::Arc<[char]>>,
    pub cursor: usize,
}

/// What went wrong. Data packs try many things that come to nothing, and nobody hears of it: the
/// text is only made for those who do.
#[derive(Clone, Debug)]
enum Msg {
    Key(Cow<'static, str>),
    Tr(Cow<'static, str>, Vec<Text>),
    Text(Text),
}

impl Msg {
    fn text(self) -> Text {
        match self {
            Msg::Key(key) => Text::key(&key),
            Msg::Tr(key, args) => Text::tr(&key, args),
            Msg::Text(t) => t,
        }
    }
}

impl PartialEq for Msg {
    fn eq(&self, other: &Msg) -> bool {
        self.clone().text() == other.clone().text()
    }
}

impl CmdError {
    pub fn new(msg: Text) -> Self {
        CmdError { msg: Msg::Text(msg), input: None, cursor: 0 }
    }
    pub fn key(key: impl Into<Cow<'static, str>>) -> Self {
        CmdError { msg: Msg::Key(key.into()), input: None, cursor: 0 }
    }
    pub fn tr(key: impl Into<Cow<'static, str>>, args: Vec<Text>) -> Self {
        CmdError { msg: Msg::Tr(key.into(), args), input: None, cursor: 0 }
    }
    /// What went wrong, without where.
    pub fn msg(&self) -> Text {
        self.msg.clone().text()
    }
    pub fn into_msg(self) -> Text {
        self.msg.text()
    }
    /// The same error, pointing at the reader's position.
    pub fn at(mut self, r: &Reader) -> Self {
        self.input = Some(r.s.clone());
        self.cursor = r.pos;
        self
    }
    pub fn at_pos(mut self, r: &Reader, pos: usize) -> Self {
        self.input = Some(r.s.clone());
        self.cursor = pos;
        self
    }
    /// `CommandSyntaxException.getMessage`: the message and the place in one line.
    pub fn message(&self) -> String {
        let mut out = self.msg().to_plain();
        if let Some(chars) = &self.input {
            let cursor = self.cursor.min(chars.len());
            let before: String = chars[cursor.saturating_sub(10)..cursor].iter().collect();
            out += &format!(" at position {}: {}{before}<--[HERE]", self.cursor, if cursor > 10 { "..." } else { "" });
        }
        out
    }
}

pub type CResult<T> = Result<T, CmdError>;

/// Arguments of a translated message: numbers stay numbers (vanilla passes its `Integer`
/// and `Long` arguments as they are), anything else is plain text.
pub fn t(s: impl TrArg) -> Text {
    s.tr_arg()
}

/// What `t` takes.
pub trait TrArg {
    fn tr_arg(self) -> Text;
}

macro_rules! text_args {
    ($($ty:ty),*) => {$(
        impl TrArg for $ty {
            fn tr_arg(self) -> Text {
                Text::plain(self.to_string())
            }
        }
    )*};
}
text_args!(&str, String, &String, &&str, char, std::sync::Arc<str>, &std::sync::Arc<str>, std::borrow::Cow<'_, str>, &std::borrow::Cow<'_, str>, Box<str>, &Box<str>, uuid::Uuid, &uuid::Uuid);

impl TrArg for f32 {
    fn tr_arg(self) -> Text {
        Text(crate::nbt::Tag::Float(self))
    }
}

impl TrArg for f64 {
    fn tr_arg(self) -> Text {
        Text(crate::nbt::Tag::Double(self))
    }
}

macro_rules! number_args {
    ($($ty:ty),*) => {$(
        impl TrArg for $ty {
            fn tr_arg(self) -> Text {
                #[allow(irrefutable_let_patterns)]
                match i32::try_from(self) {
                    Ok(v) => Text(crate::nbt::Tag::Int(v)),
                    Err(_) => match i64::try_from(self) {
                        Ok(v) => Text(crate::nbt::Tag::Long(v)),
                        Err(_) => Text::plain(self.to_string()),
                    },
                }
            }
        }
        impl TrArg for &$ty {
            fn tr_arg(self) -> Text {
                (*self).tr_arg()
            }
        }
    )*};
}
number_args!(i8, i16, i32, i64, u8, u16, u32, u64, usize, isize);

/// A float argument as Java prints it (`2.0`, `5.999997E7`).
pub fn jf(v: f32) -> Text {
    Text(crate::nbt::Tag::Float(v))
}

/// A double argument as Java prints it.
pub fn jd(v: f64) -> Text {
    Text(crate::nbt::Tag::Double(v))
}

#[derive(Clone, Debug)]
pub struct Reader {
    /// (Shared: the parser tries each branch with a reader of its own.)
    pub s: std::sync::Arc<[char]>,
    pub pos: usize,
    /// Where tab completion asks: what may follow in the entity selector being read.
    pub hint: Option<super::suggest::Hint>,
    /// How many parts of the command (`execute as … at … run …`) lie before this place.
    pub parts: u16,
}

impl Reader {
    pub fn new(s: &str) -> Self {
        // (Plain ASCII, as nearly all is, goes straight to where it stays.)
        let s = if s.is_ascii() { s.bytes().map(char::from).collect() } else { s.chars().collect() };
        Reader { s, pos: 0, hint: None, parts: 0 }
    }
    /// What may follow here, if someone asks.
    pub fn hint(&mut self, hint: impl FnOnce() -> super::suggest::Hint) {
        if self.hint.is_some() {
            self.hint = Some(hint());
        }
    }
    pub fn slice(&self, a: usize, b: usize) -> String {
        self.s[a.min(self.s.len())..b.min(self.s.len())].iter().collect()
    }
    pub fn remaining(&self) -> String {
        self.slice(self.pos, self.s.len())
    }
    pub fn remaining_len(&self) -> usize {
        self.s.len() - self.pos
    }
    pub fn can_read_n(&self, n: usize) -> bool {
        self.pos + n <= self.s.len()
    }
    pub fn can_read(&self) -> bool {
        self.pos < self.s.len()
    }
    pub fn peek(&self) -> char {
        self.s[self.pos]
    }
    pub fn peek_at(&self, off: usize) -> Option<char> {
        self.s.get(self.pos + off).copied()
    }
    pub fn read(&mut self) -> char {
        let c = self.s[self.pos];
        self.pos += 1;
        c
    }
    pub fn skip(&mut self) {
        self.pos += 1;
    }
    pub fn skip_ws(&mut self) {
        while self.can_read() && self.peek().is_whitespace() {
            self.pos += 1;
        }
    }
    pub fn starts_with(&self, p: &str) -> bool {
        let mut i = self.pos;
        for c in p.chars() {
            if self.s.get(i) != Some(&c) {
                return false;
            }
            i += 1;
        }
        true
    }

    pub fn is_allowed_number(c: char) -> bool {
        c.is_ascii_digit() || c == '.' || c == '-'
    }
    pub fn is_quote(c: char) -> bool {
        c == '"' || c == '\''
    }
    pub fn is_unquoted(c: char) -> bool {
        c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.' || c == '+'
    }

    fn number_text(&mut self) -> (usize, String) {
        let start = self.pos;
        while self.can_read() && Self::is_allowed_number(self.peek()) {
            self.skip();
        }
        (start, self.slice(start, self.pos))
    }

    pub fn read_int(&mut self) -> CResult<i32> {
        let (start, n) = self.number_text();
        if n.is_empty() {
            return Err(CmdError::key("parsing.int.expected").at(self));
        }
        n.parse::<i32>().map_err(|_| {
            self.pos = start;
            CmdError::tr("parsing.int.invalid", vec![t(&n)]).at(self)
        })
    }
    pub fn read_long(&mut self) -> CResult<i64> {
        let (start, n) = self.number_text();
        if n.is_empty() {
            return Err(CmdError::key("parsing.long.expected").at(self));
        }
        n.parse::<i64>().map_err(|_| {
            self.pos = start;
            CmdError::tr("parsing.long.invalid", vec![t(&n)]).at(self)
        })
    }
    pub fn read_double(&mut self) -> CResult<f64> {
        let (start, n) = self.number_text();
        if n.is_empty() {
            return Err(CmdError::key("parsing.double.expected").at(self));
        }
        java_double(&n).ok_or_else(|| {
            self.pos = start;
            CmdError::tr("parsing.double.invalid", vec![t(&n)]).at(self)
        })
    }
    pub fn read_float(&mut self) -> CResult<f32> {
        let (start, n) = self.number_text();
        if n.is_empty() {
            return Err(CmdError::key("parsing.float.expected").at(self));
        }
        java_double(&n).map(|v| v as f32).ok_or_else(|| {
            self.pos = start;
            CmdError::tr("parsing.float.invalid", vec![t(&n)]).at(self)
        })
    }
    pub fn read_unquoted(&mut self) -> String {
        let start = self.pos;
        while self.can_read() && Self::is_unquoted(self.peek()) {
            self.skip();
        }
        self.slice(start, self.pos)
    }
    pub fn read_quoted(&mut self) -> CResult<String> {
        if !self.can_read() {
            return Ok(String::new());
        }
        let q = self.peek();
        if !Self::is_quote(q) {
            return Err(CmdError::key("parsing.quote.expected.start").at(self));
        }
        self.skip();
        self.read_until(q)
    }
    pub fn read_until(&mut self, term: char) -> CResult<String> {
        let mut out = String::new();
        let mut escaped = false;
        while self.can_read() {
            let c = self.read();
            if escaped {
                if c == term || c == '\\' {
                    out.push(c);
                    escaped = false;
                } else {
                    self.pos -= 1;
                    return Err(CmdError::tr("parsing.quote.escape", vec![t(c)]).at(self));
                }
            } else if c == '\\' {
                escaped = true;
            } else if c == term {
                return Ok(out);
            } else {
                out.push(c);
            }
        }
        Err(CmdError::key("parsing.quote.expected.end").at(self))
    }
    pub fn read_string(&mut self) -> CResult<String> {
        if !self.can_read() {
            return Ok(String::new());
        }
        let c = self.peek();
        if Self::is_quote(c) {
            self.skip();
            return self.read_until(c);
        }
        Ok(self.read_unquoted())
    }
    pub fn read_bool(&mut self) -> CResult<bool> {
        let start = self.pos;
        let v = self.read_string()?;
        if v.is_empty() {
            return Err(CmdError::key("parsing.bool.expected").at(self));
        }
        match v.as_str() {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => {
                self.pos = start;
                Err(CmdError::tr("parsing.bool.invalid", vec![t(&v)]).at(self))
            }
        }
    }
    pub fn expect(&mut self, c: char) -> CResult<()> {
        if !self.can_read() || self.peek() != c {
            return Err(CmdError::tr("parsing.expected", vec![t(c)]).at(self));
        }
        self.skip();
        Ok(())
    }
    /// A resource location (`namespace:path`), vanilla `Identifier.read`.
    pub fn read_id(&mut self) -> CResult<String> {
        let start = self.pos;
        while self.can_read() && is_id_char(self.peek()) {
            self.skip();
        }
        let s = self.slice(start, self.pos);
        match valid_id(&s) {
            Some(id) => Ok(id),
            None => {
                self.pos = start;
                Err(CmdError::tr("argument.id.invalid", vec![]).at(self))
            }
        }
    }
}

pub fn is_id_char(c: char) -> bool {
    c.is_ascii_digit() || c.is_ascii_lowercase() || c == '_' || c == ':' || c == '/' || c == '.' || c == '-'
}

/// Check and normalise a resource location: `minecraft:` is added when there is no namespace.
pub fn valid_id(s: &str) -> Option<String> {
    let (ns, path) = match s.split_once(':') {
        Some((n, p)) => (if n.is_empty() { "minecraft" } else { n }, p),
        None => ("minecraft", s),
    };
    let ns_ok = ns.chars().all(|c| c.is_ascii_digit() || c.is_ascii_lowercase() || c == '_' || c == '.' || c == '-');
    let path_ok = path.chars().all(|c| c.is_ascii_digit() || c.is_ascii_lowercase() || c == '_' || c == '.' || c == '-' || c == '/');
    (ns_ok && path_ok).then(|| format!("{ns}:{path}"))
}

/// Java's `UUID.fromString`: five groups of hex digits, which may leave zeros in front out.
pub fn java_uuid(s: &str) -> Option<uuid::Uuid> {
    if s.len() > 36 {
        return None;
    }
    let groups: Vec<u128> = s.split('-').map(|g| i64::from_str_radix(g, 16).ok().map(|v| v as u128)).collect::<Option<_>>()?;
    let [a, b, c, d, e] = groups[..] else { return None };
    let bits = |v: u128, n: u32| v & ((1 << n) - 1);
    Some(uuid::Uuid::from_u128(bits(a, 32) << 96 | bits(b, 16) << 80 | bits(c, 16) << 64 | bits(d, 16) << 48 | bits(e, 48)))
}

/// The path of an id in the `minecraft` namespace, or the whole id.
pub fn short_id(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

/// Java's `Double.parseDouble` for the characters Brigadier allows (digits, '.', '-').
pub fn java_double(s: &str) -> Option<f64> {
    if s.is_empty() || s == "." || s == "-" || s == "-." || s.matches('.').count() > 1 || s[1.min(s.len())..].contains('-') {
        return None;
    }
    let fixed = if let Some(r) = s.strip_prefix("-.") { format!("-0.{r}") } else if s.starts_with('.') { format!("0{s}") } else { s.to_string() };
    fixed.parse::<f64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads() {
        let mut r = Reader::new("12 -3.5 \"a \\\"b\" word true");
        assert_eq!(r.read_int().unwrap(), 12);
        r.skip();
        assert_eq!(r.read_double().unwrap(), -3.5);
        r.skip();
        assert_eq!(r.read_string().unwrap(), "a \"b");
        r.skip();
        assert_eq!(r.read_string().unwrap(), "word");
        r.skip();
        assert!(r.read_bool().unwrap());
        assert!(!r.can_read());
        let mut r = Reader::new(".5");
        assert_eq!(r.read_double().unwrap(), 0.5);
        let mut r = Reader::new("1.2.3");
        assert!(r.read_double().is_err());
        assert_eq!(valid_id("Stone"), None);
        assert_eq!(valid_id("stone").unwrap(), "minecraft:stone");
    }
}
