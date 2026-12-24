//! What a chunk keeps only for its file: the structures in it, mostly.
//!
//! A village is a few hundred pieces with some ten entries each, and every chunk near one names
//! it. As tags that is a string, a list or a table for each entry, thousands of small pieces of
//! memory for something that is read once or twice. So once a chunk has settled (`Chunk::settle`)
//! these are in one compressed piece, and most chunks have none of their own at all.

use super::stow::Small;
use crate::nbt::{self, Compound, Tag};
use std::borrow::Cow;
use std::sync::{Arc, LazyLock};

#[derive(Clone)]
pub struct Extra(Form);

#[derive(Clone)]
enum Form {
    Tags(Compound),
    Packed(Arc<Small>),
}

impl Default for Extra {
    fn default() -> Extra {
        Compound::new().into()
    }
}

impl From<Compound> for Extra {
    fn from(c: Compound) -> Extra {
        Extra(Form::Tags(c))
    }
}

impl std::fmt::Debug for Extra {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.see().fmt(f)
    }
}

impl Extra {
    pub fn see(&self) -> Cow<'_, Compound> {
        match &self.0 {
            Form::Tags(c) => Cow::Borrowed(c),
            Form::Packed(p) => Cow::Owned(unpacked(p)),
        }
    }

    /// The tags, to be written to.
    pub fn open(&mut self) -> &mut Compound {
        if let Form::Packed(p) = &self.0 {
            self.0 = Form::Tags(unpacked(p));
        }
        match &mut self.0 {
            Form::Tags(c) => c,
            Form::Packed(_) => unreachable!("they were unpacked"),
        }
    }

    pub(super) fn settle(&mut self) {
        /// That of a chunk without a structure in it or near it: one for all of them.
        static USUAL: LazyLock<Compound> = LazyLock::new(|| {
            let none = || Tag::Compound(Compound::new());
            let structures = Compound::of(vec![("starts".into(), none()), ("References".into(), none())]);
            Compound::of(vec![("status".into(), Tag::String("minecraft:full".into())), ("structures".into(), Tag::Compound(structures))])
        });
        let Form::Tags(c) = &self.0 else { return };
        if c.0.is_empty() {
            return;
        }
        if *c == *USUAL {
            self.0 = Form::Tags(USUAL.clone());
        } else if let Some(bytes) = written(c) {
            self.0 = Form::Packed(Arc::new(Small::new(&bytes)));
        }
    }

    /// Settled, as bytes that `read` makes the same of. None if it would not come out as it is.
    pub(super) fn write(&self, out: &mut Vec<u8>) -> Option<()> {
        match &self.0 {
            Form::Tags(c) if c.0.is_empty() => {}
            Form::Tags(c) => out.extend(written(c)?),
            Form::Packed(p) => out.extend(p.unpack()),
        }
        Some(())
    }

    pub(super) fn read(bytes: &[u8]) -> Extra {
        let mut c = match bytes {
            [] => Extra::default(),
            _ => nbt::read_root(bytes).expect("it was read when it was written").into(),
        };
        c.settle();
        c
    }
}

fn unpacked(p: &Small) -> Compound {
    nbt::read_root(&p.unpack()).expect("it was read when it was packed")
}

/// None if it does not come out the same again (deeper than files can be, a text longer than they
/// can hold).
fn written(c: &Compound) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    nbt::write_root(c, &mut out);
    nbt::read_root(&out).is_ok_and(|back| back == *c).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Settled, written down and read back it says the same, and can be written to.
    #[test]
    fn it_says_the_same_in_every_form() {
        let one = |k: &str, v: Tag| Compound::of(vec![(k.into(), v)]);
        let piece = one("BB", Tag::IntArray(vec![1, 2, 3, 4, 5, 6]));
        let starts = one("minecraft:village_plains", Tag::Compound(one("Children", Tag::List(10, vec![Tag::Compound(piece); 90]))));
        let structures = |starts: Compound| Tag::Compound(Compound::of(vec![("starts".into(), Tag::Compound(starts)), ("References".into(), Tag::Compound(Compound::new()))]));
        let full = || ("status".to_string(), Tag::String("minecraft:full".into()));
        for (tags, packed) in [
            (Compound::new(), false),
            (Compound::of(vec![full(), ("structures".into(), structures(Compound::new()))]), false),
            (Compound::of(vec![full(), ("structures".into(), structures(starts))]), true),
            (one("a", Tag::Int(5)), true),
        ] {
            let mut e = Extra::from(tags.clone());
            for _ in 0..2 {
                e.settle();
                assert_eq!(matches!(e.0, Form::Packed(_)), packed);
                assert_eq!(*e.see(), tags);
            }
            let mut out = Vec::new();
            e.write(&mut out).unwrap();
            let mut back = Extra::read(&out);
            assert_eq!(*back.see(), tags);
            back.open().insert("b", Tag::Int(1));
            assert_eq!(back.see().int("b"), Some(1));
            assert_eq!((e.see().int("b"), e.see().0.len()), (None, tags.0.len()));
        }
    }
}
