//! A chunk's sections as region files have them, read straight from the bytes.
//!
//! The other half of `written`: the numbers of a section's blocks and its light are looked at
//! where they are, and the few hundred palette entries, most of which name one of the same few
//! blocks, are worked out once for a chunk. As tags all that was copied before it was read.

use crate::nbt::{self, Compound, NbtError, Rd, Tag};

const BYTE: u8 = 1;
const BYTES: u8 = 7;
const LIST: u8 = 9;
const COMPOUND: u8 = 10;
const LONGS: u8 = 12;

/// A saved section.
#[derive(Default)]
pub(super) struct Section<'a> {
    pub y: i32,
    pub block_light: Option<&'a [u8]>,
    pub sky_light: Option<&'a [u8]>,
    pub blocks: Option<Values<'a>>,
    pub biomes: Option<Values<'a>>,
}

/// Its blocks or biomes.
#[derive(Default)]
pub(super) struct Values<'a> {
    pub palette: Vec<Entry<'a>>,
    pub data: Option<Longs<'a>>,
}

/// An entry of a palette.
#[derive(Clone, Copy)]
pub(super) enum Entry<'a> {
    Tag(&'a Tag),
    /// The kind of tag, and its payload.
    Bytes(u8, &'a [u8]),
}

impl Entry<'_> {
    pub fn tag(&self) -> Result<std::borrow::Cow<'_, Tag>, NbtError> {
        Ok(match self {
            Entry::Tag(t) => std::borrow::Cow::Borrowed(t),
            Entry::Bytes(kind, b) => std::borrow::Cow::Owned(nbt::read_payload(*kind, b)?),
        })
    }
}

#[derive(Clone, Copy)]
pub(super) enum Longs<'a> {
    Read(&'a [i64]),
    /// Each of them the highest byte first.
    Bytes(&'a [u8]),
}

impl Longs<'_> {
    pub fn collect(self) -> Box<[u64]> {
        match self {
            Longs::Read(l) => l.iter().map(|&l| l as u64).collect(),
            Longs::Bytes(b) => b.as_chunks().0.iter().map(|b| u64::from_be_bytes(*b)).collect(),
        }
    }
    pub fn len(self) -> usize {
        match self {
            Longs::Read(l) => l.len(),
            Longs::Bytes(b) => b.len() / 8,
        }
    }
}

/// What palette entries stand for, as far as they came up before.
pub(super) struct Known<'a, T>(Vec<(u8, &'a [u8], T)>);

impl<'a, T: Copy> Known<'a, T> {
    pub fn new() -> Self {
        Known(Vec::new())
    }
    /// `find`: from the tag, None if this is not to be remembered.
    pub fn get(&mut self, e: Entry<'a>, find: impl FnOnce(&Tag) -> Option<T>) -> Result<Option<T>, NbtError> {
        if let Entry::Bytes(kind, bytes) = e {
            if let Some(k) = self.0.iter().find(|k| k.1 == bytes && k.0 == kind) {
                return Ok(Some(k.2));
            }
            let found = find(&*e.tag()?);
            if let Some(v) = found {
                self.0.push((kind, bytes, v));
            }
            return Ok(found);
        }
        Ok(find(&*e.tag()?))
    }
}

/// The sections of a chunk that was taken apart into tags.
pub(super) fn sections_of(c: &Compound) -> Vec<Section<'_>> {
    fn values(c: &Compound) -> Values<'_> {
        Values { palette: c.list("palette").unwrap_or(&[]).iter().map(Entry::Tag).collect(), data: c.long_array("data").map(Longs::Read) }
    }
    fn section(s: &Compound) -> Section<'_> {
        Section {
            y: s.int("Y").unwrap_or(0) as i32,
            block_light: s.byte_array("BlockLight"),
            sky_light: s.byte_array("SkyLight"),
            blocks: s.compound("block_states").map(values),
            biomes: s.compound("biomes").map(values),
        }
    }
    c.list("sections").unwrap_or(&[]).iter().filter_map(Tag::as_compound).map(section).collect()
}

/// A saved chunk: its sections, and all else that is there as tags.
pub(super) fn chunk(bytes: &[u8]) -> Result<(Compound, Vec<Section<'_>>), NbtError> {
    let (mut rest, mut sections) = (Vec::new(), Vec::new());
    nbt::read_root_with(bytes, |r, name, t| {
        if (name, t) == (super::written::SECTIONS.as_bytes(), LIST) {
            return r.elements(|r, t| {
                if t != COMPOUND {
                    return r.skip(t);
                }
                sections.push(section(r)?);
                Ok(())
            });
        }
        rest.push((nbt::decode_mutf8(name), r.payload(t)?));
        Ok(())
    })?;
    Ok((Compound::of(rest), sections))
}

/// The elements of an array, behind their number.
fn array(b: &[u8]) -> &[u8] {
    &b[4..]
}

fn section<'a>(r: &mut Rd<'a>) -> Result<Section<'a>, NbtError> {
    let mut s = Section::default();
    r.fields(|r, name, t| {
        match (name, t) {
            (b"Y", BYTE) => s.y = r.raw(t)?[0] as i8 as i32,
            (b"Y", _) => s.y = r.payload(t)?.as_i64().unwrap_or(0) as i32,
            (b"BlockLight", BYTES) => s.block_light = Some(array(r.raw(t)?)),
            (b"SkyLight", BYTES) => s.sky_light = Some(array(r.raw(t)?)),
            (b"block_states", COMPOUND) => s.blocks = Some(values(r)?),
            (b"biomes", COMPOUND) => s.biomes = Some(values(r)?),
            _ => r.skip(t)?,
        }
        Ok(())
    })?;
    Ok(s)
}

fn values<'a>(r: &mut Rd<'a>) -> Result<Values<'a>, NbtError> {
    let mut v = Values::default();
    r.fields(|r, name, t| {
        match (name, t) {
            (b"palette", LIST) => r.elements(|r, t| {
                v.palette.push(Entry::Bytes(t, r.raw(t)?));
                Ok(())
            })?,
            (b"data", LONGS) => v.data = Some(Longs::Bytes(array(r.raw(t)?))),
            _ => r.skip(t)?,
        }
        Ok(())
    })?;
    Ok(v)
}
