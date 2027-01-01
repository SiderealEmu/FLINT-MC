//! How recordings write things down: a small binary form for whatever derives serde's traits.
//!
//! It says itself what is in it, so a newer Flint reads what an older one wrote: fields it does not
//! know are passed over, and those that were not there yet get their default where they have one.
//! What makes that cheap is that names are written once: the first time a struct comes by its
//! fields' names are among them, after that only its number and the values. Short texts (sounds,
//! names of blocks) are written once as well.
//!
//! Whole numbers take as many bytes as they need. So do `f64`s, which nearly all are places:
//! they are kept to 1/4096 of a block, as exact as Java's clients are told where anything is.

use serde::de::{self, DeserializeSeed, IntoDeserializer, Visitor};
use serde::ser::{self, Serialize};
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::Arc;

/// Numbers below this are a byte of their own.
const SMALL: u8 = 0x80;
const UINT: u8 = 0x80;
/// -1 - n.
const NEGATIVE: u8 = 0x81;
const NONE: u8 = 0x82;
const FALSE: u8 = 0x83;
const TRUE: u8 = 0x84;
const F32: u8 = 0x85;
const F64: u8 = 0x86;
/// An `f64` in 4096ths (zigzag).
const PLACE: u8 = 0x87;
/// An `f64` that is an `f32` as well.
const SHORT: u8 = 0x88;
const TEXT: u8 = 0x89;
/// A text that was there before, by its number.
const TEXT_AGAIN: u8 = 0x8A;
const BYTES: u8 = 0x8B;
const LIST: u8 = 0x8C;
const MAP: u8 = 0x8D;
/// A struct that comes by for the first time: how many fields, then each name and value.
const SHAPE: u8 = 0x8E;
/// One that was there before: its number, then the values.
const SHAPE_AGAIN: u8 = 0x8F;
/// One case of an enum without anything in it (its name), and with.
const CASE: u8 = 0x90;
const CASE_WITH: u8 = 0x91;
const ZERO: u8 = 0x92;

/// Texts up to this long are kept to be named by number.
const KEPT: usize = 64;
/// How deep things may lie in each other: a broken file must not use up the stack.
const DEPTH: u32 = 64;
/// Below this an `f64` is kept as it is: a speed or an attribute, more likely than a place.
const EXACT_BELOW: f64 = 8.0;

#[derive(Debug, PartialEq)]
pub struct Error(pub String);

impl Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}
impl ser::Error for Error {
    fn custom<T: Display>(m: T) -> Self {
        Error(m.to_string())
    }
}
impl de::Error for Error {
    fn custom<T: Display>(m: T) -> Self {
        Error(m.to_string())
    }
}

type R<T> = Result<T, Error>;

pub fn put_uint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

pub fn take_uint(b: &mut &[u8]) -> Option<u64> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let (&x, rest) = b.split_first()?;
        *b = rest;
        v |= ((x & 0x7F) as u64) << shift;
        if x < 0x80 {
            return Some(v);
        }
    }
    None
}

/// Which struct (or case of an enum) it is: its name's place in memory, the case, the fields.
type Which = (usize, u32, usize);

/// Writes one thing after another into `out`, all by the same numbers.
#[derive(Default)]
pub struct Writer {
    pub out: Vec<u8>,
    texts: HashMap<Box<str>, u32>,
    shapes: HashMap<Which, u32>,
    shape_count: u32,
    /// Numbers stay what they are to the last bit (`crate::journal`).
    exact: bool,
}

impl Writer {
    /// One that rounds no number.
    pub fn exact() -> Writer {
        Writer { exact: true, ..Default::default() }
    }

    /// How much it remembers, in texts and shapes.
    pub fn knows(&self) -> usize {
        self.texts.len() + self.shapes.len()
    }

    pub fn put(&mut self, v: &impl Serialize) -> R<()> {
        v.serialize(self)
    }

    fn uint(&mut self, v: u64) {
        if v < SMALL as u64 {
            return self.out.push(v as u8);
        }
        self.out.push(UINT);
        put_uint(&mut self.out, v);
    }

    fn int(&mut self, v: i64) {
        if v >= 0 {
            return self.uint(v as u64);
        }
        self.out.push(NEGATIVE);
        put_uint(&mut self.out, !(v as u64));
    }

    fn text(&mut self, s: &str) {
        if let Some(&n) = self.texts.get(s) {
            self.out.push(TEXT_AGAIN);
            return put_uint(&mut self.out, n as u64);
        }
        self.out.push(TEXT);
        put_uint(&mut self.out, s.len() as u64);
        self.out.extend_from_slice(s.as_bytes());
        if s.len() <= KEPT {
            self.texts.insert(s.into(), self.texts.len() as u32);
        }
    }

    fn shape(&mut self, name: &'static str, case: u32, fields: usize) -> Fields<'_> {
        let which = (name.as_ptr() as usize, case, fields);
        if let Some(&n) = self.shapes.get(&which) {
            self.out.push(SHAPE_AGAIN);
            put_uint(&mut self.out, n as u64);
            return Fields { w: self, new: None };
        }
        let n = self.shape_count;
        self.shape_count += 1;
        self.out.push(SHAPE);
        put_uint(&mut self.out, fields as u64);
        Fields { w: self, new: Some((which, n)) }
    }

    fn list(&mut self, len: Option<usize>) -> R<&mut Writer> {
        self.out.push(LIST);
        put_uint(&mut self.out, len.ok_or_else(|| Error("a list of unknown length".into()))? as u64);
        Ok(self)
    }
}

pub struct Fields<'a> {
    w: &'a mut Writer,
    new: Option<(Which, u32)>,
}

impl Fields<'_> {
    fn field(&mut self, name: &'static str, v: &(impl Serialize + ?Sized)) -> R<()> {
        if self.new.is_some() {
            self.w.text(name);
        }
        v.serialize(&mut *self.w)
    }

    /// (Only from now on: one inside itself was written out as well.)
    fn done(self) -> R<()> {
        if let Some((which, n)) = self.new {
            self.w.shapes.insert(which, n);
        }
        Ok(())
    }
}

impl ser::SerializeStruct for Fields<'_> {
    type Ok = ();
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, name: &'static str, v: &T) -> R<()> {
        self.field(name, v)
    }
    fn end(self) -> R<()> {
        self.done()
    }
}
impl ser::SerializeStructVariant for Fields<'_> {
    type Ok = ();
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, name: &'static str, v: &T) -> R<()> {
        self.field(name, v)
    }
    fn end(self) -> R<()> {
        self.done()
    }
}

impl<'a> ser::Serializer for &'a mut Writer {
    type Ok = ();
    type Error = Error;
    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Self;
    type SerializeStruct = Fields<'a>;
    type SerializeStructVariant = Fields<'a>;

    fn is_human_readable(&self) -> bool {
        false
    }
    fn serialize_bool(self, v: bool) -> R<()> {
        self.out.push(if v { TRUE } else { FALSE });
        Ok(())
    }
    fn serialize_i8(self, v: i8) -> R<()> {
        self.serialize_i64(v as i64)
    }
    fn serialize_i16(self, v: i16) -> R<()> {
        self.serialize_i64(v as i64)
    }
    fn serialize_i32(self, v: i32) -> R<()> {
        self.serialize_i64(v as i64)
    }
    fn serialize_i64(self, v: i64) -> R<()> {
        self.int(v);
        Ok(())
    }
    fn serialize_u8(self, v: u8) -> R<()> {
        self.serialize_u64(v as u64)
    }
    fn serialize_u16(self, v: u16) -> R<()> {
        self.serialize_u64(v as u64)
    }
    fn serialize_u32(self, v: u32) -> R<()> {
        self.serialize_u64(v as u64)
    }
    fn serialize_u64(self, v: u64) -> R<()> {
        self.uint(v);
        Ok(())
    }
    fn serialize_f32(self, v: f32) -> R<()> {
        if v.to_bits() == 0 {
            self.out.push(ZERO);
        } else {
            self.out.push(F32);
            self.out.extend_from_slice(&v.to_le_bytes());
        }
        Ok(())
    }
    fn serialize_f64(self, v: f64) -> R<()> {
        if self.exact {
            if v.to_bits() == 0 {
                self.out.push(ZERO);
            } else if (v as f32 as f64).to_bits() == v.to_bits() {
                self.out.push(SHORT);
                self.out.extend_from_slice(&(v as f32).to_le_bytes());
            } else {
                self.out.push(F64);
                self.out.extend_from_slice(&v.to_le_bytes());
            }
            return Ok(());
        }
        // (Rounded as `VecDeltaCodec` does it, so that a way from place to place stays the same.)
        let parts = (v * 4096.0 + 0.5).floor();
        if v.to_bits() == 0 {
            self.out.push(ZERO);
        } else if parts.abs() < (1u64 << 52) as f64 && (v.abs() >= EXACT_BELOW || parts / 4096.0 == v) {
            self.out.push(PLACE);
            let n = parts as i64;
            put_uint(&mut self.out, ((n << 1) ^ (n >> 63)) as u64);
        } else if (v as f32) as f64 == v {
            self.out.push(SHORT);
            self.out.extend_from_slice(&(v as f32).to_le_bytes());
        } else {
            self.out.push(F64);
            self.out.extend_from_slice(&v.to_le_bytes());
        }
        Ok(())
    }
    fn serialize_char(self, v: char) -> R<()> {
        self.serialize_u64(v as u64)
    }
    fn serialize_str(self, v: &str) -> R<()> {
        self.text(v);
        Ok(())
    }
    fn serialize_bytes(self, v: &[u8]) -> R<()> {
        self.out.push(BYTES);
        put_uint(&mut self.out, v.len() as u64);
        self.out.extend_from_slice(v);
        Ok(())
    }
    fn serialize_none(self) -> R<()> {
        self.serialize_unit()
    }
    fn serialize_some<T: Serialize + ?Sized>(self, v: &T) -> R<()> {
        v.serialize(self)
    }
    fn serialize_unit(self) -> R<()> {
        self.out.push(NONE);
        Ok(())
    }
    fn serialize_unit_struct(self, _: &'static str) -> R<()> {
        self.serialize_unit()
    }
    fn serialize_unit_variant(self, _: &'static str, _: u32, case: &'static str) -> R<()> {
        self.out.push(CASE);
        self.text(case);
        Ok(())
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(self, _: &'static str, v: &T) -> R<()> {
        v.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(self, _: &'static str, _: u32, case: &'static str, v: &T) -> R<()> {
        self.out.push(CASE_WITH);
        self.text(case);
        v.serialize(self)
    }
    fn serialize_seq(self, len: Option<usize>) -> R<Self> {
        self.list(len)
    }
    fn serialize_tuple(self, len: usize) -> R<Self> {
        self.list(Some(len))
    }
    fn serialize_tuple_struct(self, _: &'static str, len: usize) -> R<Self> {
        self.list(Some(len))
    }
    fn serialize_tuple_variant(self, _: &'static str, _: u32, case: &'static str, len: usize) -> R<Self> {
        self.out.push(CASE_WITH);
        self.text(case);
        self.list(Some(len))
    }
    fn serialize_map(self, len: Option<usize>) -> R<Self> {
        self.out.push(MAP);
        put_uint(&mut self.out, len.ok_or_else(|| Error("a map of unknown length".into()))? as u64);
        Ok(self)
    }
    fn serialize_struct(self, name: &'static str, len: usize) -> R<Fields<'a>> {
        Ok(self.shape(name, u32::MAX, len))
    }
    fn serialize_struct_variant(self, name: &'static str, i: u32, case: &'static str, len: usize) -> R<Fields<'a>> {
        self.out.push(CASE_WITH);
        self.text(case);
        Ok(self.shape(name, i, len))
    }
}

macro_rules! lists {
    ($($tr:ident $f:ident;)*) => {$(
        impl ser::$tr for &mut Writer {
            type Ok = ();
            type Error = Error;
            fn $f<T: Serialize + ?Sized>(&mut self, v: &T) -> R<()> {
                v.serialize(&mut **self)
            }
            fn end(self) -> R<()> {
                Ok(())
            }
        }
    )*};
}
lists! {
    SerializeSeq serialize_element;
    SerializeTuple serialize_element;
    SerializeTupleStruct serialize_field;
    SerializeTupleVariant serialize_field;
}
impl ser::SerializeMap for &mut Writer {
    type Ok = ();
    type Error = Error;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, v: &T) -> R<()> {
        v.serialize(&mut **self)
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, v: &T) -> R<()> {
        v.serialize(&mut **self)
    }
    fn end(self) -> R<()> {
        Ok(())
    }
}

// ---------- reading ----------

/// Reads what a [`Writer`] wrote, in the same order.
#[derive(Default)]
pub struct Reader<'b> {
    pub b: &'b [u8],
    texts: Vec<&'b str>,
    shapes: Vec<Arc<[&'b str]>>,
    depth: u32,
}

fn cut() -> Error {
    Error("it ends in the middle".into())
}

impl<'b> Reader<'b> {
    pub fn new(b: &'b [u8]) -> Self {
        Reader { b, ..Default::default() }
    }

    /// The next thing. One this Flint cannot make anything of is an error, but what comes after
    /// it can still be read.
    pub fn take<T: de::DeserializeOwned>(&mut self) -> R<T> {
        let (b, texts, shapes) = (self.b, self.texts.len(), self.shapes.len());
        self.depth = 0;
        T::deserialize(&mut *self).inspect_err(|_| {
            (self.b, self.depth) = (b, 0);
            self.texts.truncate(texts);
            self.shapes.truncate(shapes);
            // (Broken as well: then there is nothing after it.)
            if self.skip().is_err() {
                self.b = &[];
            }
        })
    }

    fn byte(&mut self) -> R<u8> {
        let (&x, rest) = self.b.split_first().ok_or_else(cut)?;
        self.b = rest;
        Ok(x)
    }

    fn uint(&mut self) -> R<u64> {
        take_uint(&mut self.b).ok_or_else(cut)
    }

    fn bytes(&mut self, n: usize) -> R<&'b [u8]> {
        let (a, rest) = self.b.split_at_checked(n).ok_or_else(cut)?;
        self.b = rest;
        Ok(a)
    }

    fn array<const N: usize>(&mut self) -> R<[u8; N]> {
        Ok(self.bytes(N)?.try_into().expect("as many as asked for"))
    }

    /// How many things follow: each is a byte at least.
    fn count(&mut self) -> R<usize> {
        let n = self.uint()? as usize;
        if n > self.b.len() { Err(cut()) } else { Ok(n) }
    }

    fn text(&mut self) -> R<&'b str> {
        match self.byte()? {
            TEXT => self.new_text(),
            TEXT_AGAIN => self.old_text(),
            t => Err(Error(format!("a text begins with {t}"))),
        }
    }

    fn new_text(&mut self) -> R<&'b str> {
        let n = self.uint()? as usize;
        let s = std::str::from_utf8(self.bytes(n)?).map_err(|_| Error("a text is none".into()))?;
        if s.len() <= KEPT {
            self.texts.push(s);
        }
        Ok(s)
    }

    fn old_text(&mut self) -> R<&'b str> {
        let n = self.uint()? as usize;
        self.texts.get(n).copied().ok_or_else(|| Error("a text that was never there".into()))
    }

    fn deeper<T>(&mut self, f: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        if self.depth >= DEPTH {
            return Err(Error("too deep".into()));
        }
        self.depth += 1;
        let r = f(self);
        self.depth -= 1;
        r
    }

    /// Pass over one thing, whatever it is.
    fn skip(&mut self) -> R<()> {
        <de::IgnoredAny as de::Deserialize>::deserialize(self).map(|_| ())
    }

    fn struct_fields(&mut self, tag: u8) -> R<(Option<usize>, Arc<[&'b str]>, usize)> {
        if tag == SHAPE {
            let n = self.count()?;
            self.shapes.push(Arc::from([]));
            return Ok((Some(self.shapes.len() - 1), Arc::from([]), n));
        }
        let n = self.uint()? as usize;
        let names = self.shapes.get(n).cloned().ok_or_else(|| Error("a shape that was never there".into()))?;
        let len = names.len();
        Ok((None, names, len))
    }

    fn value<V: Visitor<'b>>(&mut self, v: V) -> R<V::Value> {
        let tag = self.byte()?;
        match tag {
            0..SMALL => v.visit_u64(tag as u64),
            UINT => v.visit_u64(self.uint()?),
            NEGATIVE => v.visit_i64(!self.uint()? as i64),
            NONE => v.visit_unit(),
            FALSE => v.visit_bool(false),
            TRUE => v.visit_bool(true),
            ZERO => v.visit_f64(0.0),
            F32 => v.visit_f32(f32::from_le_bytes(self.array()?)),
            SHORT => v.visit_f64(f32::from_le_bytes(self.array()?) as f64),
            F64 => v.visit_f64(f64::from_le_bytes(self.array()?)),
            PLACE => {
                let n = self.uint()?;
                v.visit_f64(((n >> 1) as i64 ^ -((n & 1) as i64)) as f64 / 4096.0)
            }
            TEXT => v.visit_borrowed_str(self.new_text()?),
            TEXT_AGAIN => v.visit_borrowed_str(self.old_text()?),
            BYTES => {
                let n = self.count()?;
                v.visit_borrowed_bytes(self.bytes(n)?)
            }
            LIST => {
                let left = self.count()?;
                self.deeper(|r| r.all(left, |list| v.visit_seq(list)))
            }
            MAP => {
                let left = self.count()?;
                self.deeper(|r| r.all(left, |list| v.visit_map(Pairs(list))))
            }
            SHAPE | SHAPE_AGAIN => {
                let (new, names, len) = self.struct_fields(tag)?;
                self.deeper(|r| {
                    let mut fields = Struct { r, new: new.map(|_| Vec::with_capacity(len)), names, at: 0, len };
                    let mut s = &mut fields;
                    let got = v.visit_map(&mut *s)?;
                    // (All of it is read, whatever they wanted of it.)
                    while de::MapAccess::next_entry::<de::IgnoredAny, de::IgnoredAny>(&mut s)?.is_some() {}
                    let names = s.new.take();
                    if let (Some(i), Some(names)) = (new, names) {
                        r.shapes[i] = names.into();
                    }
                    Ok(got)
                })
            }
            CASE | CASE_WITH => {
                let case = self.text()?;
                self.deeper(|r| v.visit_enum(Case { r, case, with: tag == CASE_WITH }))
            }
            _ => Err(Error(format!("nothing begins with {tag}"))),
        }
    }

    /// A list, of which what nobody asked for is passed over.
    fn all<T>(&mut self, left: usize, f: impl FnOnce(&mut List<'_, 'b>) -> R<T>) -> R<T> {
        let mut list = List { r: self, left };
        let got = f(&mut list)?;
        for _ in 0..list.left {
            list.r.skip()?;
        }
        Ok(got)
    }
}

struct List<'a, 'b> {
    r: &'a mut Reader<'b>,
    left: usize,
}

impl<'b> de::SeqAccess<'b> for &mut List<'_, 'b> {
    type Error = Error;
    fn next_element_seed<T: DeserializeSeed<'b>>(&mut self, seed: T) -> R<Option<T::Value>> {
        if self.left == 0 {
            return Ok(None);
        }
        self.left -= 1;
        seed.deserialize(&mut *self.r).map(Some)
    }
    fn size_hint(&self) -> Option<usize> {
        Some(self.left)
    }
}

struct Pairs<'x, 'a, 'b>(&'x mut List<'a, 'b>);

impl<'b> de::MapAccess<'b> for Pairs<'_, '_, 'b> {
    type Error = Error;
    fn next_key_seed<K: DeserializeSeed<'b>>(&mut self, seed: K) -> R<Option<K::Value>> {
        if self.0.left == 0 {
            return Ok(None);
        }
        self.0.left -= 1;
        seed.deserialize(&mut *self.0.r).map(Some)
    }
    fn next_value_seed<V: DeserializeSeed<'b>>(&mut self, seed: V) -> R<V::Value> {
        seed.deserialize(&mut *self.0.r)
    }
}

struct Struct<'a, 'b> {
    r: &'a mut Reader<'b>,
    /// The names it gives itself, if it is there for the first time.
    new: Option<Vec<&'b str>>,
    names: Arc<[&'b str]>,
    at: usize,
    len: usize,
}

impl<'b> de::MapAccess<'b> for &mut Struct<'_, 'b> {
    type Error = Error;
    fn next_key_seed<K: DeserializeSeed<'b>>(&mut self, seed: K) -> R<Option<K::Value>> {
        if self.at == self.len {
            return Ok(None);
        }
        let name = match &mut self.new {
            Some(names) => {
                names.push(self.r.text()?);
                names[self.at]
            }
            None => self.names[self.at],
        };
        self.at += 1;
        seed.deserialize(de::value::BorrowedStrDeserializer::new(name)).map(Some)
    }
    fn next_value_seed<V: DeserializeSeed<'b>>(&mut self, seed: V) -> R<V::Value> {
        seed.deserialize(&mut *self.r)
    }
}

struct Case<'a, 'b> {
    r: &'a mut Reader<'b>,
    case: &'b str,
    with: bool,
}

impl<'a, 'b> de::EnumAccess<'b> for Case<'a, 'b> {
    type Error = Error;
    type Variant = Self;
    fn variant_seed<V: DeserializeSeed<'b>>(self, seed: V) -> R<(V::Value, Self)> {
        let which = seed.deserialize(IntoDeserializer::<Error>::into_deserializer(self.case))?;
        Ok((which, self))
    }
}

impl<'b> de::VariantAccess<'b> for Case<'_, 'b> {
    type Error = Error;
    fn unit_variant(self) -> R<()> {
        if self.with { self.r.skip() } else { Ok(()) }
    }
    fn newtype_variant_seed<T: DeserializeSeed<'b>>(self, seed: T) -> R<T::Value> {
        // (What is passed over asks for this whatever there is.)
        if self.with { seed.deserialize(self.r) } else { seed.deserialize(().into_deserializer()) }
    }
    fn tuple_variant<V: Visitor<'b>>(self, _: usize, v: V) -> R<V::Value> {
        self.r.value(v)
    }
    fn struct_variant<V: Visitor<'b>>(self, _: &'static [&'static str], v: V) -> R<V::Value> {
        self.r.value(v)
    }
}

impl<'de> de::Deserializer<'de> for &mut Reader<'de> {
    type Error = Error;
    fn is_human_readable(&self) -> bool {
        false
    }
    fn deserialize_any<V: Visitor<'de>>(self, v: V) -> R<V::Value> {
        self.value(v)
    }
    fn deserialize_option<V: Visitor<'de>>(self, v: V) -> R<V::Value> {
        if self.b.first() == Some(&NONE) {
            self.byte()?;
            return v.visit_none();
        }
        v.visit_some(self)
    }
    fn deserialize_newtype_struct<V: Visitor<'de>>(self, _: &'static str, v: V) -> R<V::Value> {
        v.visit_newtype_struct(self)
    }
    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf unit
        unit_struct seq tuple tuple_struct map struct enum identifier ignored_any
    }
}

/// (A name of its own, as serde would want to borrow such a text from the file.)
pub type Known = &'static str;

/// A name the game knows as `&'static str` (sounds, kinds of actors).
pub fn known<'de, D: de::Deserializer<'de>>(d: D) -> Result<Known, D::Error> {
    struct Name;
    impl Visitor<'_> for Name {
        type Value = Known;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a name")
        }
        fn visit_str<E: de::Error>(self, s: &str) -> Result<Known, E> {
            Ok(name(s))
        }
    }
    d.deserialize_str(Name)
}

/// The same text, kept for good, once. There are not many such names: of a file that has more
/// than there could be, the rest are empty.
pub fn name(s: &str) -> Known {
    static NAMES: std::sync::Mutex<(std::collections::BTreeSet<Known>, usize)> = std::sync::Mutex::new((std::collections::BTreeSet::new(), 0));
    const MOST: usize = 1 << 20;
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(n) = names.0.get(s) {
        return n;
    }
    if names.1 + s.len() > MOST {
        return "";
    }
    let n: Known = Box::leak(s.into());
    names.1 += s.len();
    names.0.insert(n);
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    enum Thing {
        Nothing,
        One(i32),
        Two(i32, String),
        Many { at: [f64; 3], list: Vec<Option<u8>>, inner: Option<Box<Thing>>, name: String },
    }

    fn many(x: f64) -> Thing {
        Thing::Many { at: [x, -64.0, 0.1], list: vec![None, Some(3), Some(200)], inner: Some(Box::new(Thing::Two(-300, "hm".into()))), name: "minecraft:pig".into() }
    }

    #[test]
    fn what_is_written_is_read() {
        let all = [Thing::Nothing, Thing::One(-1), many(100.25), many(-7.5), Thing::One(i32::MIN), Thing::Two(i32::MAX, String::new()), many(1.0 / 3.0)];
        let mut w = Writer::default();
        all.iter().for_each(|t| w.put(t).unwrap());
        let mut r = Reader::new(&w.out);
        for t in &all {
            assert_eq!(r.take::<Thing>().unwrap(), *t);
        }
        assert!(r.b.is_empty());
        // The second of a kind is short: no names again.
        let len = |t: &Thing| {
            let before = w.out.len();
            let mut w = Writer { out: Vec::new(), texts: w.texts.clone(), shapes: w.shapes.clone(), shape_count: w.shape_count, exact: false };
            w.put(t).unwrap();
            (before, w.out.len())
        };
        assert!(len(&many(100.25)).1 < 45, "{:?}", len(&many(100.25)));
    }

    #[test]
    fn places_are_kept_to_a_4096th() {
        let places = [123.456789, -30_000_000.987, 8.000_000_1, -64.0];
        let mut w = Writer::default();
        w.put(&places).unwrap();
        let back: [f64; 4] = Reader::new(&w.out).take().unwrap();
        for (a, b) in places.iter().zip(back) {
            assert_eq!((a * 4096.0f64 + 0.5).floor() / 4096.0, b);
        }
        // Speeds and the like stay as they are.
        let exact = [0.1, -0.0784000015258789, 1e-9, 7.99999];
        let mut w = Writer::default();
        w.put(&exact).unwrap();
        assert_eq!(Reader::new(&w.out).take::<[f64; 4]>().unwrap(), exact);
    }

    #[test]
    fn a_journal_rounds_nothing() {
        let all = [123.456789, -30_000_000.987, 0.0, -0.0, 0.5, f64::MAX, f64::MIN_POSITIVE, f64::INFINITY, 1.0 / 3.0];
        let mut w = Writer::exact();
        w.put(&all.to_vec()).unwrap();
        let back: Vec<f64> = Reader::new(&w.out).take().unwrap();
        assert_eq!(all.map(f64::to_bits).to_vec(), back.iter().map(|v| v.to_bits()).collect::<Vec<_>>());
    }

    #[test]
    fn other_versions_are_read() {
        #[derive(Serialize)]
        enum Newer {
            Many { at: [f64; 3], extra: (u8, Vec<u8>), list: Vec<Option<u8>>, inner: Option<Box<Newer>>, name: String },
            Unheard { of: String, by: Old },
            One(i32),
        }
        #[derive(Serialize)]
        struct Old {
            a: u8,
        }
        #[derive(Deserialize, Debug, PartialEq)]
        struct New {
            #[serde(default)]
            b: u8,
            a: u8,
        }
        let mut w = Writer::default();
        w.put(&Newer::Unheard { of: "minecraft:pig".into(), by: Old { a: 9 } }).unwrap();
        w.put(&Newer::Many { at: [1.0; 3], extra: (1, vec![1, 2]), list: vec![], inner: None, name: "minecraft:pig".into() }).unwrap();
        w.put(&Newer::One(5)).unwrap();
        w.put(&Old { a: 7 }).unwrap();
        let mut r = Reader::new(&w.out);
        // What nobody knows is left out, and the texts and shapes that were in it are known after it.
        assert!(r.take::<Thing>().is_err());
        assert_eq!(r.take::<Thing>().unwrap(), Thing::Many { at: [1.0; 3], list: vec![], inner: None, name: "minecraft:pig".into() });
        assert_eq!(r.take::<Thing>().unwrap(), Thing::One(5));
        assert_eq!(r.take::<New>().unwrap(), New { b: 0, a: 7 });
    }

    #[test]
    fn rubbish_is_an_error() {
        let mut w = Writer::default();
        (0..4).for_each(|i| w.put(&many(i as f64 * 77.7)).unwrap());
        for i in 0..w.out.len() {
            for x in [0, 1, 0x80, 0x8C, 0x8E, 0x8F, 0x91, 0xFF] {
                let mut b = w.out.clone();
                b[i] = x;
                let mut r = Reader::new(&b);
                while !r.b.is_empty() {
                    let left = r.b.len();
                    let _ = r.take::<Thing>();
                    assert!(r.b.len() < left);
                }
            }
            let _ = Reader::new(&w.out[..i]).take::<Thing>();
        }
        assert!(Reader::new(&[LIST, 1].repeat(100_000)).take::<de::IgnoredAny>().is_err());
    }
}
