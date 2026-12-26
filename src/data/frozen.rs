//! Tables from names to a few bytes that are made once and never change: the files in vanilla's
//! packs, the texts of the game.
//!
//! A `HashMap<String, String>` keeps three blocks for each entry, each with room to spare. Here
//! all names and values lie one after the other in one block, and beside it is a row of
//! numbers, twice as many as there are entries or less, that say where an entry begins.

use rustc_hash::FxHasher;
use std::hash::Hasher;

/// The names with their values. An entry is the name's length (u16, little-endian), the name,
/// and the value, as long as whoever made the table knows it to be.
pub struct Frozen {
    entries: Box<[u8]>,
    /// Where the entry begins that a name's hash leads to (or the next free place after it),
    /// and one more: 0 is a free place. A power of two of them.
    slots: Box<[u32]>,
}

impl Frozen {
    /// `starts` tells where each entry begins. Of two entries with one name the later counts.
    pub fn new(entries: Box<[u8]>, starts: &[u32]) -> Frozen {
        // (At least a fifth stays free, so that a search ends soon.)
        let size = (starts.len() * 5 / 4 + 1).next_power_of_two();
        let mut t = Frozen { entries, slots: vec![0; size].into() };
        for &s in starts {
            let at = t.find(t.name(s as usize)).unwrap_or_else(|free| free);
            t.slots[at] = s + 1;
        }
        t
    }

    fn name(&self, start: usize) -> &[u8] {
        let e = &self.entries[start..];
        &e[2..2 + u16::from_le_bytes([e[0], e[1]]) as usize]
    }

    /// The slot that leads to this name, or else the one where it would be.
    fn find(&self, name: &[u8]) -> Result<usize, usize> {
        let mut h = FxHasher::default();
        h.write(name);
        let mut at = h.finish() as usize & (self.slots.len() - 1);
        loop {
            match self.slots[at] {
                0 => return Err(at),
                s if self.name(s as usize - 1) == name => return Ok(at),
                _ => at = (at + 1) & (self.slots.len() - 1),
            }
        }
    }

    /// What follows this name in its entry.
    pub fn get(&self, name: &str) -> Option<&[u8]> {
        let start = self.slots[self.find(name.as_bytes()).ok()?] as usize - 1;
        Some(&self.entries[start + 2 + name.len()..])
    }

    /// All names, in the order of the entries.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        let mut starts: Vec<u32> = self.slots.iter().filter(|&&s| s != 0).map(|s| s - 1).collect();
        starts.sort_unstable();
        starts.into_iter().map(|s| std::str::from_utf8(self.name(s as usize)).expect("names are text"))
    }
}

/// A table of texts by name.
pub struct Texts(Frozen);

impl Texts {
    pub fn get(&self, name: &str) -> Option<&str> {
        let v = self.0.get(name)?;
        let len = u32::from_le_bytes(v[..4].try_into().expect("four bytes")) as usize;
        Some(std::str::from_utf8(&v[4..4 + len]).expect("a text"))
    }

    pub fn contains_key(&self, name: &str) -> bool {
        self.0.get(name).is_some()
    }

    /// All of them, in the order they came.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.names().filter_map(|name| Some((name, self.get(name)?)))
    }

    /// From a JSON object with nothing but texts in it.
    pub fn from_json(json: &[u8]) -> serde_json::Result<Texts> {
        serde_json::from_slice(json)
    }
}

impl Default for Texts {
    fn default() -> Texts {
        Texts(Frozen::new(Box::default(), &[]))
    }
}

impl<'de> serde::Deserialize<'de> for Texts {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Texts, D::Error> {
        struct Read;
        impl<'de> serde::de::Visitor<'de> for Read {
            type Value = Texts;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object of texts")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<Texts, A::Error> {
                let (mut entries, mut starts) = (Vec::new(), Vec::new());
                while let Some((k, v)) = m.next_entry::<String, String>()? {
                    let len = u16::try_from(k.len()).map_err(|_| serde::de::Error::custom("a name too long"))?;
                    starts.push(entries.len() as u32);
                    entries.extend(len.to_le_bytes());
                    entries.extend(k.as_bytes());
                    entries.extend((v.len() as u32).to_le_bytes());
                    entries.extend(v.as_bytes());
                }
                Ok(Texts(Frozen::new(entries.into(), &starts)))
            }
        }
        d.deserialize_map(Read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The game's own texts, as a plain map has them; and names that are not there.
    #[test]
    fn texts_are_as_in_a_map() {
        let json = crate::vanilla::lang_json();
        let map: std::collections::HashMap<String, String> = serde_json::from_slice(&json).unwrap();
        let t = Texts::from_json(&json).unwrap();
        assert!(map.len() > 5000);
        for (k, v) in &map {
            assert_eq!(t.get(k), Some(v.as_str()), "{k}");
            assert_eq!(t.get(&format!("{k}.")), map.get(&format!("{k}.")).map(String::as_str));
        }
        let mut names: Vec<&str> = t.0.names().collect();
        names.sort_unstable();
        let mut all: Vec<&str> = map.keys().map(String::as_str).collect();
        all.sort_unstable();
        assert_eq!(names, all);
        assert!(!t.contains_key("") && !Texts::default().contains_key("a"));
        // The later of two counts, as in a map.
        let t = Texts::from_json(br#"{"a": "1", "b": "\u00fc", "a": "", "": "x"}"#).unwrap();
        assert_eq!((t.get("a"), t.get("b"), t.get(""), t.get("c")), (Some(""), Some("ü"), Some("x"), None));
        assert!(Texts::from_json(br#"{"a": 1}"#).is_err());
    }
}
