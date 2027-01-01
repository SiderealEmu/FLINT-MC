//! What a Java client thinks a click in a screen came to (`HashedStack`): the item, how many, and
//! a number for each component instead of what is in it. Whoever guessed right is told nothing
//! (`RemoteSlot.matches`), so nothing jumps back on a slow connection while they click on.
//!
//! The numbers are vanilla's `HashOps.CRC32C_INSTANCE` over the saved form of a component.

use super::ItemStack;
use super::item::{component_id, component_name};
use crate::nbt::{Compound, Tag};
use crate::net::buf::{DResult, DecodeError, Put, Reader};

/// What a click came to, as the client sees it: the screen's slots that changed, and the cursor.
#[derive(Clone, Debug, Default, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Guess {
    pub slots: Vec<(i16, Hashed)>,
    pub cursor: Hashed,
}

/// A stack without what its components say (`HashedStack`); None is an empty one.
#[derive(Clone, Debug, Default, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Hashed(Option<Stack>);

#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
struct Stack {
    item: i32,
    count: i32,
    /// Component number and hash, in order.
    added: Vec<(i32, i32)>,
    removed: Vec<i32>,
}

impl Hashed {
    /// `HashedStack.STREAM_CODEC`.
    pub fn read(r: &mut Reader) -> DResult<Hashed> {
        if !r.bool()? {
            return Ok(Hashed(None));
        }
        let (item, count) = (r.var()?, r.var()?);
        let some = |r: &mut Reader| match r.var()? {
            n @ 0..=256 => Ok(n),
            _ => Err(DecodeError("bad hashed stack")),
        };
        let mut added = Vec::new();
        for _ in 0..some(r)? {
            added.push((r.var()?, r.i32_be()?));
        }
        let mut removed = Vec::new();
        for _ in 0..some(r)? {
            removed.push(r.var()?);
        }
        added.sort_unstable();
        removed.sort_unstable();
        Ok(Hashed(Some(Stack { item, count, added, removed })))
    }

    pub fn write(&self, b: &mut Vec<u8>) {
        b.bool(self.0.is_some());
        let Some(s) = &self.0 else { return };
        b.var(s.item);
        b.var(s.count);
        b.var(s.added.len() as i32);
        for &(id, hash) in &s.added {
            b.var(id);
            b.i32_be(hash);
        }
        b.var(s.removed.len() as i32);
        s.removed.iter().for_each(|&id| b.var(id));
    }

    /// The same with an older game's numbers of items and components turned into today's. What
    /// is not there today is like no stack at all.
    pub fn renumbered(self, item: impl Fn(i32) -> Option<i32>, component: impl Fn(i32) -> Option<i32>) -> Hashed {
        let Some(s) = self.0 else { return self };
        let now = || {
            let mut added = s.added.iter().map(|&(id, h)| Some((component(id)?, h))).collect::<Option<Vec<_>>>()?;
            let mut removed = s.removed.iter().map(|&id| component(id)).collect::<Option<Vec<_>>>()?;
            added.sort_unstable();
            removed.sort_unstable();
            Some(Stack { item: item(s.item)?, count: s.count, added, removed })
        };
        Hashed(Some(now().unwrap_or(Stack { item: 0, count: -1, added: Vec::new(), removed: Vec::new() })))
    }

    /// `HashedStack.create`.
    pub fn of(s: &ItemStack) -> Hashed {
        if s.is_empty() {
            return Hashed(None);
        }
        let (mut added, mut removed) = (Vec::new(), Vec::new());
        for (k, v) in s.components.iter().flat_map(|c| &c.0) {
            if let Some(id) = k.strip_prefix("!minecraft:").and_then(component_id) {
                removed.push(id as i32);
            } else if let Some(name) = k.strip_prefix("minecraft:")
                && let Some(id) = component_id(name)
            {
                added.push((id as i32, hash(v, as_it_is(name)) as i32));
            }
        }
        added.sort_unstable();
        removed.sort_unstable();
        Hashed(Some(Stack { item: s.id as i32, count: s.count as i32, added, removed }))
    }

    /// `HashedStack.matches`: is `s` what the client has?
    pub fn is(&self, s: &ItemStack) -> bool {
        match &self.0 {
            None => s.is_empty(),
            // (Nothing is worked out when it can't be the same.)
            Some(h) => {
                let parts = s.components.as_ref().map_or(0, |c| c.0.len());
                h.item == s.id as i32
                    && h.count == s.count as i32
                    && !s.is_empty()
                    && h.added.len() + h.removed.len() == parts
                    && h.added.iter().all(|&(id, _)| component_name(id).is_some_and(|n| s.component(n).is_some()))
                    && *self == Hashed::of(s)
            }
        }
    }
}

/// Is a component kept as the tag it is? In all others a byte is a yes or no.
fn as_it_is(name: &str) -> bool {
    matches!(name, "custom_data" | "entity_data" | "bucket_entity_data" | "block_entity_data")
}

/// `HashOps` over a tag.
fn hash(v: &Tag, raw: bool) -> u32 {
    let mut c = Crc::new();
    match v {
        Tag::Byte(b) if raw => c.put(&[6, *b as u8]),
        Tag::Byte(b) => c.put(&[13, (*b != 0) as u8]),
        Tag::Short(n) => c.one(7, &n.to_le_bytes()),
        Tag::Int(n) => c.one(8, &n.to_le_bytes()),
        Tag::Long(n) => c.one(9, &n.to_le_bytes()),
        Tag::Float(n) => c.one(10, &n.to_le_bytes()),
        Tag::Double(n) => c.one(11, &n.to_le_bytes()),
        Tag::String(s) => return text(s),
        Tag::ByteArray(l) => {
            c.one(14, l);
            c.put(&[15]);
        }
        Tag::IntArray(l) => {
            c.put(&[16]);
            l.iter().for_each(|n| c.put(&n.to_le_bytes()));
            c.put(&[17]);
        }
        Tag::LongArray(l) => {
            c.put(&[18]);
            l.iter().for_each(|n| c.put(&n.to_le_bytes()));
            c.put(&[19]);
        }
        Tag::List(_, l) => {
            c.put(&[4]);
            l.iter().for_each(|t| c.put(&hash(t, raw).to_le_bytes()));
            c.put(&[5]);
        }
        Tag::Compound(m) => return map(m, raw),
    }
    c.end()
}

fn text(s: &str) -> u32 {
    let units: Vec<u16> = s.encode_utf16().collect();
    let mut c = Crc::new();
    c.one(12, &(units.len() as i32).to_le_bytes());
    units.iter().for_each(|u| c.put(&u.to_le_bytes()));
    c.end()
}

fn map(m: &Compound, raw: bool) -> u32 {
    let of = |(k, v): &(String, Tag)| {
        // (The two numbers that are saved as bytes: a rocket's flight and an effect's level.)
        let raw = raw || matches!(k.as_str(), "flight_duration" | "amplifier") || k.strip_prefix("minecraft:").is_some_and(as_it_is);
        (text(k), hash(v, raw))
    };
    let mut l: Vec<(u32, u32)> = m.0.iter().map(of).collect();
    l.sort_unstable();
    let mut c = Crc::new();
    c.put(&[2]);
    for (k, v) in l {
        c.put(&k.to_le_bytes());
        c.put(&v.to_le_bytes());
    }
    c.put(&[3]);
    c.end()
}

/// CRC-32C (Castagnoli), as Guava's `Hashing.crc32c()`.
struct Crc(u32);

impl Crc {
    fn new() -> Crc {
        Crc(!0)
    }

    fn put(&mut self, bytes: &[u8]) {
        const TABLE: [u32; 256] = {
            let mut t = [0; 256];
            let mut i = 0;
            while i < 256 {
                let (mut c, mut k) = (i as u32, 0);
                while k < 8 {
                    c = if c & 1 != 0 { 0x82f6_3b78 ^ (c >> 1) } else { c >> 1 };
                    k += 1;
                }
                t[i] = c;
                i += 1;
            }
            t
        };
        for b in bytes {
            self.0 = TABLE[((self.0 ^ *b as u32) & 255) as usize] ^ (self.0 >> 8);
        }
    }

    fn one(&mut self, kind: u8, bytes: &[u8]) {
        self.put(&[kind]);
        self.put(bytes);
    }

    fn end(self) -> u32 {
        !self.0
    }
}
