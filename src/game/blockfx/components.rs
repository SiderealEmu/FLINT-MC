//! Java network form of the item components the block-interaction features own (sign text
//! and wax so far). `item.rs` asks here for the components it does not know itself.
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
        _ => false,
    }
}

/// Read a component's value from the wire.
pub fn decode(name: &str, r: &mut Reader) -> DResult<Tag> {
    Ok(match name {
        "sign_text_front" | "sign_text_back" => {
            let mut c = Compound::new();
            let mut four = |r: &mut Reader| -> DResult<Tag> {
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
            Tag::String(format!("minecraft:{}", song.name))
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
}
