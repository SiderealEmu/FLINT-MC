//! JSON files people write by hand (data packs, lists of the server), read as vanilla's reader reads them:
//! a byte order mark at the start is no mistake, bytes that are no UTF-8 are shown as such, and what is
//! nested goes 255 levels deep.

use serde::de::{Deserialize, Error as _};
use serde_json::{Deserializer, Error, Value};
use std::borrow::Cow;

/// Gson's `JsonReader.DEFAULT_NESTING_LIMIT`.
const DEEPEST: usize = 255;

fn text(bytes: &[u8]) -> Cow<'_, str> {
    String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
}

/// Whether lists and objects lie deeper in one another than vanilla reads.
fn too_deep(text: &str) -> bool {
    let (mut depth, mut quoted, mut escaped) = (0usize, false, false);
    for b in text.bytes() {
        match b {
            _ if escaped => escaped = false,
            b'\\' if quoted => escaped = true,
            b'"' => quoted = !quoted,
            b'[' | b'{' if !quoted => {
                depth += 1;
                if depth > DEEPEST {
                    return true;
                }
            }
            b']' | b'}' if !quoted => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    false
}

fn first(text: &str, end: bool) -> Result<Value, Error> {
    if too_deep(text) {
        return Err(Error::custom(format!("Nesting limit {DEEPEST} reached")));
    }
    let mut d = Deserializer::from_str(text);
    d.disable_recursion_limit();
    let v = Value::deserialize(&mut d)?;
    if end {
        d.end()?;
    }
    Ok(v)
}

/// `StrictJsonParser.parse`: one value and nothing after it.
pub fn read(bytes: &[u8]) -> Result<Value, Error> {
    let text = text(bytes);
    // (Nothing at all is a null: `Streams.parse`.)
    if text.trim_ascii().is_empty() { Ok(Value::Null) } else { first(&text, true) }
}

/// `GsonHelper.parse`, which reads pack.mcmeta: whatever follows the first value is not looked at.
pub fn read_first(bytes: &[u8]) -> Result<Value, Error> {
    first(&text(bytes), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The number nearest to what is written, as Java's `Double.parseDouble` finds it.
    #[test]
    fn numbers_are_read_to_the_last_bit() {
        for text in ["0.9147152149950137", "-0.11901279701341419", "0.1", "1e-7", "123456789.12345679"] {
            let read = read(text.as_bytes()).unwrap().as_f64().unwrap();
            assert_eq!(read.to_bits(), text.parse::<f64>().unwrap().to_bits(), "{text}");
        }
    }

    #[test]
    fn files_are_read_as_vanilla_reads_them() {
        let one = serde_json::json!({"a": 1});
        assert_eq!(read(b"\xef\xbb\xbf{\"a\": 1}\r\n").unwrap(), one);
        assert!(read(b"{\"a\": 1}\n# made by hand").is_err());
        assert_eq!(read_first(b"{\"a\": 1}\n# made by hand").unwrap(), one);
        assert!(read(b"{\"a\": 1,}").is_err() && read(b"{a: 1}").is_err());
        assert_eq!((read(b"").unwrap(), read(b" \n").unwrap()), (Value::Null, Value::Null));
        assert_eq!(read(b"\"\xff\"").unwrap(), "\u{fffd}");
        let nested = |n: usize| format!("{}\"[[\\\"[[\"{}", "[".repeat(n), "]".repeat(n));
        assert!(read(nested(255).as_bytes()).is_ok());
        assert!(read(nested(256).as_bytes()).is_err());
    }
}
