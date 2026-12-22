//! SNBT (stringified NBT), vanilla 26.x grammar (`SnbtGrammar`): numbers with suffixes,
//! underscores, hex and binary; single or double quoted strings with escapes; unquoted
//! strings; `true`/`false`; typed arrays; lists that mix types; `bool(..)` and `uuid(..)`.

use super::reader::{CResult, CmdError, Reader, t};
use crate::nbt::{Compound, Tag};

/// Parse one SNBT value at the reader.
pub fn parse_tag(r: &mut Reader) -> CResult<Tag> {
    value(r, 0)
}

/// Parse a compound (`{...}`).
pub fn parse_compound(r: &mut Reader) -> CResult<Compound> {
    r.skip_ws();
    if !r.can_read() || r.peek() != '{' {
        return Err(CmdError::tr("parsing.expected", vec![t('{')]).at(r));
    }
    match value(r, 0)? {
        Tag::Compound(c) => Ok(c),
        _ => Err(CmdError::key("argument.nbt.expected_compound").at(r)),
    }
}

/// Parse a whole string as SNBT.
pub fn parse_str(s: &str) -> CResult<Tag> {
    let mut r = Reader::new(s);
    let v = value(&mut r, 0)?;
    r.skip_ws();
    if r.can_read() {
        return Err(CmdError::key("argument.nbt.trailing").at(&r));
    }
    Ok(v)
}

fn err(r: &Reader, key: &str) -> CmdError {
    CmdError::key(key).at(r)
}

fn value(r: &mut Reader, depth: u32) -> CResult<Tag> {
    if depth > 512 {
        return Err(err(r, "snbt.parser.too_deep"));
    }
    r.skip_ws();
    if !r.can_read() {
        return Err(err(r, "snbt.parser.expected_unquoted_string"));
    }
    match r.peek() {
        '{' => {
            r.skip();
            let mut c = Compound::new();
            loop {
                r.skip_ws();
                if !r.can_read() {
                    return Err(CmdError::tr("parsing.expected", vec![t('}')]).at(r));
                }
                if r.peek() == '}' {
                    r.skip();
                    return Ok(Tag::Compound(c));
                }
                let key = if Reader::is_quote(r.peek()) { quoted(r)? } else { r.read_unquoted() };
                if key.is_empty() {
                    return Err(err(r, "snbt.parser.empty_key"));
                }
                r.skip_ws();
                r.expect(':')?;
                let v = value(r, depth + 1)?;
                c.insert(key, v);
                r.skip_ws();
                if r.can_read() && r.peek() == ',' {
                    r.skip();
                } else if !(r.can_read() && r.peek() == '}') {
                    return Err(CmdError::tr("parsing.expected", vec![t('}')]).at(r));
                }
            }
        }
        '[' => {
            r.skip();
            // Typed arrays: [B; ...], [I; ...], [L; ...].
            if let (Some(k), Some(';')) = (r.peek_at(0), r.peek_at(1)) {
                if matches!(k, 'B' | 'I' | 'L') {
                    r.pos += 2;
                    let mut vals: Vec<i64> = Vec::new();
                    loop {
                        r.skip_ws();
                        if r.can_read() && r.peek() == ']' {
                            r.skip();
                            break;
                        }
                        let v = value(r, depth + 1)?;
                        let n = match (&v, k) {
                            (Tag::Byte(x), _) => *x as i64,
                            (Tag::Short(x), 'I' | 'L') => *x as i64,
                            (Tag::Int(x), 'I' | 'L') => *x as i64,
                            (Tag::Long(x), 'L') => *x,
                            _ => return Err(err(r, "snbt.parser.invalid_array_element_type")),
                        };
                        vals.push(n);
                        r.skip_ws();
                        if r.can_read() && r.peek() == ',' {
                            r.skip();
                        } else if !(r.can_read() && r.peek() == ']') {
                            return Err(CmdError::tr("parsing.expected", vec![t(']')]).at(r));
                        }
                    }
                    return Ok(match k {
                        'B' => Tag::ByteArray(vals.into_iter().map(|v| v as u8).collect()),
                        'I' => Tag::IntArray(vals.into_iter().map(|v| v as i32).collect()),
                        _ => Tag::LongArray(vals),
                    });
                }
            }
            let mut items = Vec::new();
            loop {
                r.skip_ws();
                if !r.can_read() {
                    return Err(CmdError::tr("parsing.expected", vec![t(']')]).at(r));
                }
                if r.peek() == ']' {
                    r.skip();
                    break;
                }
                items.push(value(r, depth + 1)?);
                r.skip_ws();
                if r.can_read() && r.peek() == ',' {
                    r.skip();
                } else if !(r.can_read() && r.peek() == ']') {
                    return Err(CmdError::tr("parsing.expected", vec![t(']')]).at(r));
                }
            }
            Ok(make_list(items))
        }
        '"' | '\'' => Ok(Tag::String(quoted(r)?)),
        c if matches!(c, '+' | '-' | '.') || c.is_ascii_digit() => number(r),
        _ => {
            let start = r.pos;
            let word = r.read_unquoted();
            if word.is_empty() {
                return Err(err(r, "snbt.parser.expected_unquoted_string"));
            }
            r.skip_ws();
            if r.can_read() && r.peek() == '(' {
                r.skip();
                let mut args = Vec::new();
                loop {
                    r.skip_ws();
                    if r.can_read() && r.peek() == ')' {
                        r.skip();
                        break;
                    }
                    args.push(value(r, depth + 1)?);
                    r.skip_ws();
                    if r.can_read() && r.peek() == ',' {
                        r.skip();
                    } else if !(r.can_read() && r.peek() == ')') {
                        return Err(CmdError::tr("parsing.expected", vec![t(')')]).at(r));
                    }
                }
                return match (word.as_str(), args.as_slice()) {
                    ("bool", [v]) => match v {
                        Tag::Byte(_) | Tag::Short(_) | Tag::Int(_) | Tag::Long(_) | Tag::Float(_) | Tag::Double(_) => Ok(Tag::Byte((v.as_f64().unwrap_or(0.0) != 0.0) as i8)),
                        _ => Err(err(r, "snbt.parser.expected_number_or_boolean")),
                    },
                    ("uuid", [Tag::String(s)]) => match uuid::Uuid::parse_str(s) {
                        Ok(u) => Ok(uuid_tag(&u)),
                        Err(_) => Err(err(r, "snbt.parser.expected_string_uuid")),
                    },
                    _ => {
                        r.pos = start;
                        Err(CmdError::tr("snbt.parser.no_such_operation", vec![t(format!("{word}/{}", args.len()))]).at(r))
                    }
                };
            }
            if word.eq_ignore_ascii_case("true") {
                Ok(Tag::Byte(1))
            } else if word.eq_ignore_ascii_case("false") {
                Ok(Tag::Byte(0))
            } else {
                Ok(Tag::String(word))
            }
        }
    }
}

/// A UUID as vanilla stores it: four ints, most significant first.
pub fn uuid_tag(u: &uuid::Uuid) -> Tag {
    let b = u.as_bytes();
    Tag::IntArray((0..4).map(|i| i32::from_be_bytes(b[i * 4..i * 4 + 4].try_into().unwrap())).collect())
}

/// A list; elements of mixed types are wrapped in compounds (`{"": value}`) like vanilla's
/// `ListTag` does when it has to store them in one list.
pub fn make_list(items: Vec<Tag>) -> Tag {
    let Some(first) = items.first() else { return Tag::List(0, Vec::new()) };
    let id = first.id();
    if items.iter().all(|i| i.id() == id) {
        return Tag::List(id, items);
    }
    Tag::List(
        10,
        items
            .into_iter()
            .map(|i| match i {
                Tag::Compound(c) if !c.0.is_empty() => Tag::Compound(c),
                other => {
                    let mut c = Compound::new();
                    c.insert("", other);
                    Tag::Compound(c)
                }
            })
            .collect(),
    )
}

fn quoted(r: &mut Reader) -> CResult<String> {
    let q = r.read();
    let mut out = String::new();
    while r.can_read() {
        let c = r.read();
        if c == q {
            return Ok(out);
        }
        if c != '\\' {
            out.push(c);
            continue;
        }
        if !r.can_read() {
            break;
        }
        let e = r.read();
        match e {
            '\\' | '"' | '\'' => out.push(e),
            'b' => out.push('\u{8}'),
            's' => out.push(' '),
            't' => out.push('\t'),
            'n' => out.push('\n'),
            'f' => out.push('\u{c}'),
            'r' => out.push('\r'),
            'x' | 'u' | 'U' => {
                let n = match e {
                    'x' => 2,
                    'u' => 4,
                    _ => 8,
                };
                let hex = r.slice(r.pos, r.pos + n);
                let code = u32::from_str_radix(&hex, 16).ok().filter(|_| hex.len() == n).and_then(char::from_u32);
                match code {
                    Some(ch) => {
                        out.push(ch);
                        r.pos += n;
                    }
                    None => return Err(CmdError::tr("snbt.parser.expected_hex_escape", vec![t(n)]).at(r)),
                }
            }
            'N' => {
                // \N{name}: only the names we can resolve without a Unicode table.
                r.expect('{')?;
                let name = r.read_until('}')?;
                match name.to_ascii_uppercase().as_str() {
                    "SPACE" => out.push(' '),
                    "SNOWMAN" => out.push('☃'),
                    _ => return Err(err(r, "snbt.parser.invalid_character_name")),
                }
            }
            other => {
                r.pos -= 1;
                return Err(CmdError::tr("parsing.quote.escape", vec![t(other)]).at(r));
            }
        }
    }
    Err(err(r, "parsing.quote.expected.end"))
}

fn number(r: &mut Reader) -> CResult<Tag> {
    let start = r.pos;
    let mut s = String::new();
    while r.can_read() && (r.peek().is_ascii_alphanumeric() || matches!(r.peek(), '+' | '-' | '.' | '_')) {
        // Stop at a sign that is not the first character or an exponent sign.
        let c = r.peek();
        if (c == '+' || c == '-') && !s.is_empty() && !s.ends_with(['e', 'E']) {
            break;
        }
        s.push(c);
        r.skip();
    }
    let fail = |r: &mut Reader| {
        r.pos = start;
        Err(CmdError::tr("snbt.parser.number_parse_failure", vec![t(&s)]).at(r))
    };
    let lower = s.to_ascii_lowercase();
    let (neg, body) = match lower.strip_prefix('-') {
        Some(b) => (true, b.to_string()),
        None => (false, lower.strip_prefix('+').unwrap_or(&lower).to_string()),
    };
    let body = body.replace('_', "");
    // Integers: hex, binary, decimal, with optional signed/unsigned prefix and type suffix.
    let int_suffix = |b: &str| -> Option<(String, char, bool)> {
        for (suf, ty) in [("ub", 'b'), ("sb", 'b'), ("us", 's'), ("ss", 's'), ("ui", 'i'), ("si", 'i'), ("ul", 'l'), ("sl", 'l')] {
            if let Some(x) = b.strip_suffix(suf) {
                return Some((x.to_string(), ty, suf.starts_with('u')));
            }
        }
        for ty in ['b', 's', 'i', 'l'] {
            if let Some(x) = b.strip_suffix(ty) {
                return Some((x.to_string(), ty, false));
            }
        }
        None
    };
    let (radix, digits) = if let Some(h) = body.strip_prefix("0x") {
        (16, h.to_string())
    } else if let Some(bn) = body.strip_prefix("0b").filter(|x| !x.is_empty() && x.chars().next().is_some_and(|c| c == '0' || c == '1')) {
        (2, bn.to_string())
    } else {
        (10, body.clone())
    };
    let (digits, ty, unsigned) = if radix == 16 {
        // In hex, b is a digit: only the two-letter suffixes or s/i/l count.
        match int_suffix(&digits) {
            Some((d, ty, u)) if ty != 'b' || digits.ends_with("ub") || digits.ends_with("sb") => (d, Some(ty), u),
            _ => (digits, None, false),
        }
    } else {
        match int_suffix(&digits) {
            Some((d, ty, u)) => (d, Some(ty), u),
            None => (digits, None, false),
        }
    };
    if radix != 10 || (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())) {
        let Ok(mut v) = i128::from_str_radix(&digits, radix) else { return fail(r) };
        if neg {
            v = -v;
        }
        let ty = ty.unwrap_or('i');
        let (lo, hi, umax): (i128, i128, i128) = match ty {
            'b' => (i8::MIN as i128, i8::MAX as i128, u8::MAX as i128),
            's' => (i16::MIN as i128, i16::MAX as i128, u16::MAX as i128),
            'l' => (i64::MIN as i128, i64::MAX as i128, u64::MAX as i128),
            _ => (i32::MIN as i128, i32::MAX as i128, u32::MAX as i128),
        };
        let v = if radix != 10 || unsigned {
            if v < lo || v > umax {
                return fail(r);
            }
            if v > hi { v - umax - 1 } else { v }
        } else {
            if v < lo || v > hi {
                return fail(r);
            }
            v
        };
        return Ok(match ty {
            'b' => Tag::Byte(v as i8),
            's' => Tag::Short(v as i16),
            'l' => Tag::Long(v as i64),
            _ => Tag::Int(v as i32),
        });
    }
    // Floating point: optional f/d suffix.
    let (num, ty) = if let Some(x) = body.strip_suffix('f') {
        (x.to_string(), 'f')
    } else if let Some(x) = body.strip_suffix('d') {
        (x.to_string(), 'd')
    } else {
        (body.clone(), 'd')
    };
    let ok = !num.is_empty() && num.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | '+' | '-')) && num.chars().any(|c| c.is_ascii_digit());
    let parsed = if ok { num.parse::<f64>().ok().filter(|v| v.is_finite()) } else { None };
    match parsed {
        Some(v) => {
            let v = if neg { -v } else { v };
            Ok(if ty == 'f' { Tag::Float(v as f32) } else { Tag::Double(v) })
        }
        None => fail(r),
    }
}

/// Vanilla's SNBT text for a tag (`SnbtPrinterTagVisitor`'s compact form, as `/data get`
/// prints it).
pub fn to_snbt(t: &Tag) -> String {
    let mut s = String::new();
    write(t, &mut s);
    s
}

fn quote(s: &str, out: &mut String) {
    let q = if s.contains('"') && !s.contains('\'') { '\'' } else { '"' };
    out.push(q);
    for c in s.chars() {
        if c == q || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push(q);
}

fn write(t: &Tag, out: &mut String) {
    match t {
        Tag::Byte(v) => out.push_str(&format!("{v}b")),
        Tag::Short(v) => out.push_str(&format!("{v}s")),
        Tag::Int(v) => out.push_str(&v.to_string()),
        Tag::Long(v) => out.push_str(&format!("{v}L")),
        Tag::Float(v) => out.push_str(&format!("{}f", java_float(tag_zero(*v as f64), true))),
        Tag::Double(v) => out.push_str(&format!("{}d", java_float(tag_zero(*v), false))),
        Tag::String(s) => quote(s, out),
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
            for (i, (k, v)) in c.0.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if !k.is_empty() && k.chars().all(Reader::is_unquoted) {
                    out.push_str(k);
                } else {
                    quote(k, out);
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
    if v != 0.0 && !(1e-3..1e7).contains(&a) {
        // Java switches to "computerized scientific notation": 1.0E7, 1.5E-4.
        let e = if single { format!("{:e}", v as f32) } else { format!("{v:e}") };
        let (m, x) = e.split_once('e').unwrap_or((&e, "0"));
        let m = if m.contains('.') { m.to_string() } else { format!("{m}.0") };
        return format!("{m}E{x}");
    }
    let s = if single { format!("{}", v as f32) } else { format!("{v}") };
    if s.contains('.') || s.contains('e') {
        s
    } else {
        format!("{s}.0")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
    }
}
