//! Java network form of the item components the block-interaction features own (sign text
//! and wax, jukebox songs, book pages). `item.rs` asks here for the components it does not
//! know itself.
//! Components keep vanilla's save format in the stack; these are their stream codecs.

use crate::nbt::{Compound, Tag};
use crate::net::buf::{DResult, DecodeError, Put, Reader};

/// A text component in a list as saved: mixed lists come wrapped as `{"": value}`.
fn unwrapped(t: &Tag) -> &Tag {
    match t {
        Tag::Compound(c) if c.0.len() == 1 && c.0[0].0.is_empty() => &c.0[0].1,
        _ => t,
    }
}

fn read_nbt(r: &mut Reader) -> DResult<Tag> {
    let (t, used) = crate::nbt::read_network(r.buf).map_err(|_| DecodeError("bad nbt"))?;
    r.skip(used)?;
    Ok(t)
}

/// A list of text components as vanilla saves it: strings when all are plain.
fn text_list(lines: Vec<Tag>) -> Tag {
    let id = if lines.iter().all(|t| matches!(t, Tag::String(_))) { 8 } else { 10 };
    Tag::List(id, lines)
}

/// Vanilla `Filterable`: a value and what the chat filter made of it. Saved as
/// `{raw, filtered}`, or as the bare value.
pub fn filterable(t: &Tag) -> (&Tag, Option<&Tag>) {
    let t = unwrapped(t);
    match t {
        Tag::Compound(c) if c.get("raw").is_some() => (c.get("raw").unwrap(), c.get("filtered")),
        _ => (t, None),
    }
}

/// A `Filterable` as vanilla saves it.
pub fn filterable_tag(raw: Tag, filtered: Option<Tag>) -> Tag {
    let mut c = Compound::new();
    c.insert("raw", raw);
    if let Some(f) = filtered {
        c.insert("filtered", f);
    }
    Tag::Compound(c)
}

/// The pages of a book component as saved (`writable_book_content` or
/// `written_book_content`); a book without the list has none.
pub fn book_pages(content: &Tag) -> &[Tag] {
    content.as_compound().and_then(|c| c.list("pages")).unwrap_or(&[])
}

/// Vanilla's limits: pages a book and quill sends, characters a page, characters a title.
pub const BOOK_PAGES: usize = 100;
pub const PAGE_CHARS: usize = 1024;
pub const TITLE_CHARS: usize = 32;

fn write_filterable_str(b: &mut Vec<u8>, t: &Tag) -> bool {
    let (raw, filtered) = filterable(t);
    let Some(raw) = raw.as_str() else { return false };
    b.str(raw);
    match filtered.and_then(Tag::as_str) {
        Some(f) => {
            b.bool(true);
            b.str(f);
        }
        None => b.bool(false),
    }
    true
}

fn read_filterable_str(r: &mut Reader, max: usize) -> DResult<Tag> {
    let raw = Tag::String(r.str(max)?.to_string());
    let filtered = if r.bool()? { Some(Tag::String(r.str(max)?.to_string())) } else { None };
    Ok(filterable_tag(raw, filtered))
}

/// Write a component's value; false when this is not one of ours or the value is malformed
/// (the component then stays off the wire).
pub fn encode(name: &str, v: &Tag, b: &mut Vec<u8>) -> bool {
    match name {
        // `SignText.STREAM_CODEC`: four lines, the filtered lines if they differ, colour, glow.
        "sign_text_front" | "sign_text_back" => {
            let Tag::Compound(c) = v else { return false };
            let Some(lines) = c.list("messages").filter(|l| l.len() == 4) else { return false };
            for l in lines {
                crate::nbt::write_network(unwrapped(l), b);
            }
            match c.list("filtered_messages").filter(|l| l.len() == 4) {
                Some(f) => {
                    b.bool(true);
                    for l in f {
                        crate::nbt::write_network(unwrapped(l), b);
                    }
                }
                None => b.bool(false),
            }
            b.var(c.str("color").and_then(crate::game::banner::dye_id).unwrap_or(15) as i32);
            b.bool(c.int("has_glowing_text").unwrap_or(0) != 0);
            true
        }
        // `Unit`.
        "waxed" => true,
        // `JukeboxPlayable`: a holder of the `jukebox_song` registry (its id + 1).
        "jukebox_playable" => {
            let Some(id) = v.as_str().or_else(|| v.as_compound().and_then(|c| c.str("song"))).and_then(super::tables::song_by_name) else { return false };
            b.var(id as i32 + 1);
            true
        }
        // `WritableBookContent.STREAM_CODEC`: up to 100 filterable strings.
        "writable_book_content" => {
            let pages = book_pages(v);
            if pages.len() > BOOK_PAGES {
                return false;
            }
            let start = b.len();
            b.var(pages.len() as i32);
            for p in pages {
                if !write_filterable_str(b, p) {
                    b.truncate(start);
                    return false;
                }
            }
            true
        }
        // `WrittenBookContent.STREAM_CODEC`: title, author, generation, pages as text
        // components, and whether selectors and scores in them were worked out.
        "written_book_content" => {
            let Tag::Compound(c) = v else { return false };
            let (Some(title), Some(author)) = (c.get("title"), c.str("author")) else { return false };
            let start = b.len();
            if !write_filterable_str(b, title) {
                b.truncate(start);
                return false;
            }
            b.str(author);
            b.var(c.int("generation").unwrap_or(0).clamp(0, 3) as i32);
            let pages = book_pages(v);
            b.var(pages.len() as i32);
            for p in pages {
                let (raw, filtered) = filterable(p);
                crate::nbt::write_network(raw, b);
                match filtered {
                    Some(f) => {
                        b.bool(true);
                        crate::nbt::write_network(f, b);
                    }
                    None => b.bool(false),
                }
            }
            b.bool(c.int("resolved").unwrap_or(0) != 0);
            true
        }
        _ => false,
    }
}

/// Read a component's value from the wire.
pub fn decode(name: &str, r: &mut Reader) -> DResult<Tag> {
    Ok(match name {
        "sign_text_front" | "sign_text_back" => {
            let mut c = Compound::new();
            let four = |r: &mut Reader| -> DResult<Tag> {
                let mut lines = Vec::with_capacity(4);
                for _ in 0..4 {
                    lines.push(read_nbt(r)?);
                }
                Ok(text_list(lines))
            };
            c.insert("messages", four(r)?);
            if r.bool()? {
                c.insert("filtered_messages", four(r)?);
            }
            let color = crate::game::banner::DYES.get(r.var()? as usize).ok_or(DecodeError("bad dye"))?;
            c.insert("color", Tag::String(color.to_string()));
            c.insert("has_glowing_text", Tag::Byte(r.bool()? as i8));
            Tag::Compound(c)
        }
        "waxed" => Tag::Compound(Compound::new()),
        "jukebox_playable" => {
            // 0 would be a song written out in full, which only data packs make.
            let id = r.var()? - 1;
            let song = u16::try_from(id).ok().and_then(super::tables::song).ok_or(DecodeError("unknown song"))?;
            Tag::String(crate::data::start_files::full(song.name))
        }
        "writable_book_content" => {
            let n = r.var()?;
            if !(0..=BOOK_PAGES as i32).contains(&n) {
                return Err(DecodeError("too many pages"));
            }
            let mut pages = Vec::with_capacity(n as usize);
            for _ in 0..n {
                pages.push(read_filterable_str(r, PAGE_CHARS)?);
            }
            let mut c = Compound::new();
            c.insert("pages", Tag::List(10, pages));
            Tag::Compound(c)
        }
        "written_book_content" => {
            let mut c = Compound::new();
            c.insert("title", read_filterable_str(r, TITLE_CHARS)?);
            c.insert("author", Tag::String(r.str(32767)?.to_string()));
            let generation = r.var()?;
            if !(0..=3).contains(&generation) {
                return Err(DecodeError("bad book generation"));
            }
            if generation != 0 {
                c.insert("generation", Tag::Int(generation));
            }
            let n = r.var()?;
            // Every page takes at least two bytes.
            if n < 0 || n as usize > r.remaining() {
                return Err(DecodeError("too many pages"));
            }
            let mut pages = Vec::with_capacity(n as usize);
            for _ in 0..n {
                let raw = read_nbt(r)?;
                let filtered = if r.bool()? { Some(read_nbt(r)?) } else { None };
                pages.push(filterable_tag(raw, filtered));
            }
            if !pages.is_empty() {
                c.insert("pages", Tag::List(10, pages));
            }
            if r.bool()? {
                c.insert("resolved", Tag::Byte(1));
            }
            Tag::Compound(c)
        }
        _ => return Err(DecodeError("unsupported component")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_text_round_trips() {
        let mut styled = Compound::new();
        styled.insert("text", Tag::String("b".into()));
        styled.insert("color", Tag::String("red".into()));
        let mut c = Compound::new();
        c.insert("messages", Tag::List(10, vec![Tag::String("a".into()), Tag::Compound(styled), Tag::String("".into()), Tag::String("d".into())]));
        c.insert("color", Tag::String("lime".into()));
        c.insert("has_glowing_text", Tag::Byte(1));
        let mut b = Vec::new();
        assert!(encode("sign_text_front", &Tag::Compound(c.clone()), &mut b));
        let mut r = Reader::new(&b);
        let back = decode("sign_text_front", &mut r).unwrap();
        assert_eq!(r.remaining(), 0);
        assert_eq!(back, Tag::Compound(c));
        // Four plain lines, black, unlit: the default on every sign item.
        let mut plain = Compound::new();
        plain.insert("messages", Tag::List(8, vec![Tag::String("".into()); 4]));
        plain.insert("color", Tag::String("black".into()));
        plain.insert("has_glowing_text", Tag::Byte(0));
        let mut b = Vec::new();
        assert!(encode("sign_text_back", &Tag::Compound(plain.clone()), &mut b));
        assert_eq!(decode("sign_text_back", &mut Reader::new(&b)).unwrap(), Tag::Compound(plain));
        assert!(!encode("sign_text_front", &Tag::String("no".into()), &mut Vec::new()));
    }

    #[test]
    fn book_contents_round_trip() {
        // A book and quill: plain pages, one with a filtered form.
        let mut c = Compound::new();
        c.insert("pages", Tag::List(10, vec![filterable_tag(Tag::String("one".into()), None), filterable_tag(Tag::String("two".into()), Some(Tag::String("***".into())))]));
        let mut b = Vec::new();
        assert!(encode("writable_book_content", &Tag::Compound(c.clone()), &mut b));
        assert_eq!(b, [2, 3, b'o', b'n', b'e', 0, 3, b't', b'w', b'o', 1, 3, b'*', b'*', b'*']);
        let mut r = Reader::new(&b);
        assert_eq!(decode("writable_book_content", &mut r).unwrap(), Tag::Compound(c));
        assert_eq!(r.remaining(), 0);
        // Pages typed in a command are bare strings; a book with no pages is an empty list.
        let mut bare = Compound::new();
        bare.insert("pages", Tag::List(8, vec![Tag::String("one".into())]));
        let mut b = Vec::new();
        assert!(encode("writable_book_content", &Tag::Compound(bare), &mut b));
        assert_eq!(b, [1, 3, b'o', b'n', b'e', 0]);
        let mut b = Vec::new();
        assert!(encode("writable_book_content", &Tag::Compound(Compound::new()), &mut b));
        assert_eq!(b, [0]);
        assert_eq!(decode("writable_book_content", &mut Reader::new(&b)).unwrap(), {
            let mut c = Compound::new();
            c.insert("pages", Tag::List(10, vec![]));
            Tag::Compound(c)
        });
        // More than 100 pages never go out, and never come in.
        let mut many = Compound::new();
        many.insert("pages", Tag::List(8, vec![Tag::String("x".into()); 101]));
        assert!(!encode("writable_book_content", &Tag::Compound(many), &mut Vec::new()));
        assert!(decode("writable_book_content", &mut Reader::new(&[101])).is_err());

        // A signed book: styled pages are compounds.
        let mut styled = Compound::new();
        styled.insert("text", Tag::String("red".into()));
        styled.insert("color", Tag::String("red".into()));
        let mut w = Compound::new();
        w.insert("title", filterable_tag(Tag::String("Title".into()), None));
        w.insert("author", Tag::String("Scribe".into()));
        w.insert("generation", Tag::Int(2));
        w.insert("pages", Tag::List(10, vec![filterable_tag(Tag::String("plain".into()), None), filterable_tag(Tag::Compound(styled), None)]));
        w.insert("resolved", Tag::Byte(1));
        let mut b = Vec::new();
        assert!(encode("written_book_content", &Tag::Compound(w.clone()), &mut b));
        let mut r = Reader::new(&b);
        assert_eq!(decode("written_book_content", &mut r).unwrap(), Tag::Compound(w));
        assert_eq!(r.remaining(), 0);
        // Without a title or an author it is no book.
        assert!(!encode("written_book_content", &Tag::Compound(Compound::new()), &mut Vec::new()));
    }
}
