//! JSON that is kept for later. A tree of `Value`s takes ten times the room of the text it was
//! read from, each name and each number a block of memory of its own. Here it is one stretch of
//! bytes, on the disk at that ([`Cold`]), and made into a tree again for who asks. The tree is
//! the same to the last bit, which text does not promise of numbers.

use crate::memory::Cold;
use serde_json::{Map, Number, Value};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct Packed(Cold);

const NULL: u8 = 0;
const FALSE: u8 = 1;
const TRUE: u8 = 2;
const WHOLE: u8 = 3;
/// Below zero: how far below -1.
const BELOW: u8 = 4;
const FLOAT: u8 = 5;
const TEXT: u8 = 6;
const LIST: u8 = 7;
const TABLE: u8 = 8;

impl Packed {
    pub fn new(v: &Value) -> Packed {
        let mut w = Writer::default();
        w.value(v);
        Packed(Cold::new(w.out))
    }

    /// The tree. Null if the disk does not give it back, which is told.
    pub fn open(&self) -> Value {
        let bytes = self.0.read().unwrap_or_else(|e| {
            log::error!("cannot read back a file of a data pack or a plugin: {e}");
            vec![NULL]
        });
        Reader { b: &bytes, at: 0, names: Vec::new() }.value()
    }
}

#[derive(Default)]
struct Writer<'a> {
    out: Vec<u8>,
    /// The texts so far: one that comes again is only named.
    names: HashMap<&'a str, u64>,
}

impl<'a> Writer<'a> {
    fn number(&mut self, mut n: u64) {
        while n >= 0x80 {
            self.out.push(n as u8 | 0x80);
            n >>= 7;
        }
        self.out.push(n as u8);
    }

    /// 0 and a new text, or which of those before it is.
    fn text(&mut self, s: &'a str) {
        if let Some(&n) = self.names.get(s) {
            return self.number(n);
        }
        self.names.insert(s, self.names.len() as u64 + 1);
        self.out.push(0);
        self.number(s.len() as u64);
        self.out.extend_from_slice(s.as_bytes());
    }

    fn value(&mut self, v: &'a Value) {
        match v {
            Value::Null => self.out.push(NULL),
            Value::Bool(b) => self.out.push(if *b { TRUE } else { FALSE }),
            Value::Number(n) => {
                if let Some(n) = n.as_u64() {
                    self.out.push(WHOLE);
                    self.number(n);
                } else if let Some(n) = n.as_i64() {
                    self.out.push(BELOW);
                    self.number(!n as u64);
                } else {
                    self.out.push(FLOAT);
                    self.out.extend_from_slice(&n.as_f64().unwrap_or_default().to_le_bytes());
                }
            }
            Value::String(s) => {
                self.out.push(TEXT);
                self.text(s);
            }
            Value::Array(l) => {
                self.out.push(LIST);
                self.number(l.len() as u64);
                l.iter().for_each(|v| self.value(v));
            }
            Value::Object(o) => {
                self.out.push(TABLE);
                self.number(o.len() as u64);
                for (k, v) in o {
                    self.text(k);
                    self.value(v);
                }
            }
        }
    }
}

/// Reads what a `Writer` wrote, and nothing else.
struct Reader<'a> {
    b: &'a [u8],
    at: usize,
    names: Vec<&'a str>,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> &'a [u8] {
        self.at += n;
        &self.b[self.at - n..self.at]
    }

    fn number(&mut self) -> u64 {
        let (mut n, mut shift) = (0, 0);
        loop {
            let b = self.take(1)[0];
            n |= (b as u64 & 0x7f) << shift;
            if b < 0x80 {
                return n;
            }
            shift += 7;
        }
    }

    fn text(&mut self) -> String {
        let n = self.number() as usize;
        if n > 0 {
            return self.names[n - 1].to_string();
        }
        let len = self.number() as usize;
        let s = std::str::from_utf8(self.take(len)).unwrap_or_default();
        self.names.push(s);
        s.to_string()
    }

    fn value(&mut self) -> Value {
        match self.take(1)[0] {
            NULL => Value::Null,
            FALSE => Value::Bool(false),
            TRUE => Value::Bool(true),
            WHOLE => Value::from(self.number()),
            BELOW => Value::from(!self.number() as i64),
            FLOAT => Number::from_f64(f64::from_le_bytes(self.take(8).try_into().unwrap())).map_or(Value::Null, Value::Number),
            TEXT => Value::String(self.text()),
            LIST => {
                let n = self.number() as usize;
                let mut l = Vec::with_capacity(n);
                l.extend((0..n).map(|_| self.value()));
                Value::Array(l)
            }
            _ => {
                let n = self.number() as usize;
                Value::Object(Map::from_iter((0..n).map(|_| (self.text(), self.value()))))
            }
        }
    }
}

/// A file as it is while many are read and checked, and later packed.
#[derive(Clone, Debug)]
pub enum Held {
    Open(Arc<Value>),
    Packed(Packed),
}

impl Held {
    pub fn get(&self) -> Arc<Value> {
        match self {
            Held::Open(v) => v.clone(),
            Held::Packed(p) => Arc::new(p.open()),
        }
    }

    pub fn packed(&self) -> Held {
        match self {
            Held::Open(v) => Held::Packed(Packed::new(v)),
            Held::Packed(p) => Held::Packed(p.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_tree_comes_back_the_same() {
        let numbers = json!([0, 127, 128, u64::MAX, -1, -128, -129, i64::MIN, 0.0, -0.0, 1.0, 0.1, 5e-324, f64::MAX, 0.1 + 0.2, 100.0 / 3.0]);
        let deep = (0..500).fold(json!("in"), |v, i| if i % 2 == 0 { json!([v]) } else { json!({ "a": v }) });
        for v in [json!(null), json!(true), json!(""), json!([]), json!({}), json!({"": {"a": "a", "b": ["a", "ä", "\u{0}", "𝄞"]}, "a": false}), deep, numbers.clone()] {
            let back = Packed::new(&v).open();
            assert_eq!(back, v);
            assert_eq!(back.to_string(), v.to_string());
        }
        let bits = |v: &Value| v.as_array().unwrap().iter().map(|n| (n.is_f64(), n.as_f64().unwrap().to_bits())).collect::<Vec<_>>();
        assert_eq!(bits(&Packed::new(&numbers).open()), bits(&numbers));
    }

    /// All of vanilla's own files.
    #[test]
    fn vanillas_files_come_back_the_same() {
        let pack = crate::vanilla::datapack();
        let (mut text, mut packed, mut files) = (0, 0, 0);
        for bytes in pack.names().filter_map(|n| pack.get(n)) {
            let Ok(v) = serde_json::from_slice::<Value>(&bytes) else { continue };
            let p = Packed::new(&v);
            assert_eq!(p.open(), v);
            text += v.to_string().len();
            packed += p.0.len();
            files += 1;
        }
        assert!(files > 3000 && packed < text, "{files} files: {packed} bytes of {text}");
    }
}
