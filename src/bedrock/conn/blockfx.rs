//! Bedrock packets of the block-interaction features: the sign editor (OpenSign, and the
//! BlockActorData a client sends back when the editor closes), a book and quill being
//! written (BookEdit) and pages turned on a lectern (LecternUpdate).

use super::*;
use crate::game::blockfx::{Act, Drive, Fx};
use crate::nbt::{Compound, Tag};
use crate::net::buf::{DResult, DecodeError};

/// The container type of a lectern's screen.
pub(super) const CONTAINER_LECTERN: u8 = 25;

/// Nesting allowed in NBT a client sends.
const MAX_DEPTH: u32 = 16;

fn nbt_str<'a>(r: &mut Reader<'a>) -> DResult<&'a str> {
    let n = r.uvar()? as usize;
    std::str::from_utf8(r.take(n)?).map_err(|_| DecodeError("invalid utf-8"))
}

fn nbt_len(r: &mut Reader) -> DResult<usize> {
    let n = r.zz32()?;
    // Every element takes at least a byte, so a longer list cannot be real.
    if n < 0 || n as usize > r.remaining() {
        return Err(DecodeError("bad nbt length"));
    }
    Ok(n as usize)
}

fn nbt_payload(r: &mut Reader, id: u8, depth: u32) -> DResult<Tag> {
    if depth > MAX_DEPTH {
        return Err(DecodeError("nbt too deep"));
    }
    crate::nbt::takes(2 * crate::nbt::TAG_BYTES)?;
    Ok(match id {
        1 => Tag::Byte(r.u8()? as i8),
        2 => Tag::Short(r.i16_le()?),
        3 => Tag::Int(r.zz32()?),
        4 => Tag::Long(r.zz64()?),
        5 => Tag::Float(r.f32_le()?),
        6 => Tag::Double(f64::from_le_bytes(r.take(8)?.try_into().unwrap())),
        7 => {
            let n = nbt_len(r)?;
            Tag::ByteArray(r.take(n)?.to_vec())
        }
        8 => Tag::String(nbt_str(r)?.to_string()),
        9 => {
            let et = r.u8()?;
            let n = nbt_len(r)?;
            if et == 0 && n > 0 {
                return Err(DecodeError("bad nbt list"));
            }
            let mut v = Vec::with_capacity(n.min(64));
            for _ in 0..n {
                v.push(nbt_payload(r, et, depth + 1)?);
            }
            Tag::List(et, v)
        }
        10 => {
            let mut c = Compound::new();
            loop {
                let t = r.u8()?;
                if t == 0 {
                    break;
                }
                let k = nbt_str(r)?.to_string();
                let v = nbt_payload(r, t, depth + 1)?;
                c.0.push((k, v));
            }
            Tag::Compound(c)
        }
        11 => {
            let n = nbt_len(r)?;
            let mut v = Vec::with_capacity(n.min(64));
            for _ in 0..n {
                v.push(r.zz32()?);
            }
            Tag::IntArray(v)
        }
        12 => {
            let n = nbt_len(r)?;
            let mut v = Vec::with_capacity(n.min(64));
            for _ in 0..n {
                v.push(r.zz64()?);
            }
            Tag::LongArray(v)
        }
        _ => return Err(DecodeError("bad nbt tag")),
    })
}

/// A root compound in Bedrock's network NBT (the reverse of `nbt::write_bedrock_network`).
pub(super) fn read_bedrock_nbt(r: &mut Reader) -> DResult<Compound> {
    if r.u8()? != 10 {
        return Err(DecodeError("nbt root is not a compound"));
    }
    nbt_str(r)?;
    match nbt_payload(r, 10, 0)? {
        Tag::Compound(c) => Ok(c),
        _ => unreachable!(),
    }
}

/// How far a jukebox is heard.
const JUKEBOX_RANGE: f32 = crate::plugin::arts::JUKEBOX_RANGE as f32;

impl Conn {
    /// A jukebox in view plays a song, for so many ticks already.
    fn record_plays(&mut self, pos: [i32; 3], song: u16, ticks: i64) {
        let Some(s) = crate::game::blockfx::tables::song(song) else { return };
        self.record_ends(pos);
        self.record_handle += 1;
        let handle = self.record_handle;
        self.records.push((pos, song, handle));
        let (name, pitch, volume) = match s.bedrock {
            Some(record) => (record.into(), 1.0, 1.0),
            None => crate::bedrock::sounds::carried(s.sound, JUKEBOX_RANGE),
        };
        self.play_sound_from(&name, pos.map(|v| v as f32 + 0.5), volume, pitch, Some((handle, ticks as f32 / 20.0)));
        self.send(RECORD_STARTED, |b| {
            b.block_pos(pos[0], pos[1], pos[2]);
            b.u64_le(handle);
        });
    }

    /// A jukebox fell silent, or is no longer in view: its music goes on until the client is
    /// told to stop it.
    fn record_ends(&mut self, pos: [i32; 3]) {
        if let Some(i) = self.records.iter().position(|(at, ..)| *at == pos) {
            let (.., handle) = self.records.swap_remove(i);
            self.send(UPDATE_SOUND, |b| {
                b.u64_le(handle);
                b.uvar(0); // stop
                b.u8(0);
            });
        }
    }

    /// All of them, as the player leaves the dimension.
    pub(super) fn records_end(&mut self) {
        while let Some(&(pos, ..)) = self.records.first() {
            self.record_ends(pos);
        }
    }

    /// Those whose chunk the client forgets, as its circle of chunks moves.
    pub(super) fn records_out_of_view(&mut self, c: ChunkPos, r: i32) {
        while let Some(&(pos, ..)) = self.records.iter().find(|(at, ..)| {
            let p = ChunkPos::of_block(at[0], at[2]);
            (p.x - c.x).pow(2) + (p.z - c.z).pow(2) > (r + 1).pow(2)
        }) {
            self.record_ends(pos);
        }
    }

    pub(super) fn fx_event(&mut self, fx: &Fx) {
        match fx {
            Fx::OpenSign { pos, front, .. } => {
                self.send(OPEN_SIGN, |b| {
                    b.block_pos(pos[0], pos[1], pos[2]);
                    b.bool(*front);
                });
            }
            Fx::BlockActor { pos, state, data } => {
                if self.loaded.contains(&ChunkPos::of_block(pos[0], pos[2])) {
                    if let Some(a) = crate::world::encode::bedrock_block_actor(pos[0], pos[1], pos[2], *state, Some(data)) {
                        self.send(BLOCK_ACTOR_DATA, |b| {
                            b.block_pos(pos[0], pos[1], pos[2]);
                            crate::nbt::write_bedrock_network(&a, b);
                        });
                    }
                }
            }
            Fx::Record { pos, song } => {
                if self.loaded.contains(&ChunkPos::of_block(pos[0], pos[2])) {
                    self.record_plays(*pos, *song, 0);
                }
            }
            Fx::RecordGoes { pos, song, ticks } => {
                if self.loaded.contains(&ChunkPos::of_block(pos[0], pos[2])) && !self.records.iter().any(|(at, plays, _)| at == pos && plays == song) {
                    self.record_plays(*pos, *song, *ticks);
                }
            }
            // The record's name over the hotbar.
            Fx::NowPlaying { song } => {
                if let Some(s) = crate::game::blockfx::tables::song(*song) {
                    self.send(TEXT, |b| {
                        b.bool(true); // translated
                        b.u8(2); // category: message with parameters
                        b.u8(4); // jukebox popup
                        b.str("record.nowPlaying");
                        b.uvar(1);
                        b.str(&s.bedrock_name());
                        b.bool(false); // not queued behind the popup showing
                        b.str(""); // xuid
                        b.str(""); // platform chat id
                        b.bool(false); // no filtered message
                    });
                }
            }
            Fx::RecordEnds { pos, .. } => self.record_ends(*pos),
            Fx::Call { sound, pos, range } => {
                let (name, pitch, volume) = crate::bedrock::sounds::carried(sound, *range);
                self.play_sound(&name, pos.map(|v| v as f32), volume, pitch);
            }
            Fx::BedrockSound { name, pos, volume, pitch } => {
                if self.loaded.contains(&ChunkPos::of_block(pos[0].floor() as i32, pos[2].floor() as i32)) {
                    self.play_sound(name, [pos[0] as f32, pos[1] as f32, pos[2] as f32], *volume, *pitch);
                }
            }
            // As Mojang's server: the block's breaking particles without their sound (level
            // event 2021 at the block's corner), then the sound of the last stroke.
            Fx::Brushed { pos, state } => {
                if self.loaded.contains(&ChunkPos::of_block(pos[0], pos[2])) {
                    let block = data::java_to_bedrock()[*state as usize] as i32;
                    self.send(LEVEL_EVENT, |b| {
                        b.zz32(2021);
                        b.vec3(pos[0] as f32, pos[1] as f32, pos[2] as f32);
                        b.zz32(block);
                    });
                    self.send(LEVEL_SOUND_EVENT, |b| {
                        b.str("brush_completed");
                        b.vec3(pos[0] as f32 + 0.5, pos[1] as f32 + 0.5, pos[2] as f32 + 0.5);
                        b.zz32(block);
                        b.str("");
                        b.bool(false); // baby
                        b.bool(false); // relative volume
                        b.i64_le(-1);
                        b.bool(false); // no separate firing position
                    });
                }
            }
            Fx::UseRanOut { stack } => {
                let (item, ..) = crate::bedrock::item::ids(stack);
                self.send(COMPLETED_USING_ITEM, |b| {
                    b.i16_le(item);
                    b.i32_le(-1);
                });
            }
            Fx::OpenLectern { window, pos, .. } => {
                self.lectern = Some(*window);
                self.send(CONTAINER_OPEN, |b| {
                    b.u8(*window);
                    b.u8(CONTAINER_LECTERN);
                    b.block_pos(pos[0], pos[1], pos[2]);
                    b.zz64(-1);
                });
            }
            Fx::Driven { by, ticks } => self.driven(*by, *ticks),
            // Bedrock clients open books on their own, and read a lectern's page from its
            // block actor.
            Fx::OpenBook { .. } | Fx::LecternPage { .. } => {}
        }
    }

    /// MovementEffect: its own player is moved by this from now on, for so many ticks.
    pub(super) fn driven(&mut self, by: Drive, ticks: i32) {
        let (id, now) = (self.id, self.input_tick);
        self.send(MOVEMENT_EFFECT, |b| {
            b.uvar64(id as u64);
            b.zz32(by as i32);
            b.zz32(ticks);
            b.uvar64(now);
        });
    }

    /// Where a lodestone compass with this tracking handle points: the client asks before it
    /// draws the needle.
    pub(super) fn lodestone_place(&mut self, handle: i32) {
        let place = crate::bedrock::item::tracked_place(handle);
        self.send(POSITION_TRACKING_DB_SERVER_BROADCAST, |b| {
            b.u8(if place.is_some() { 0 } else { 2 }); // update, or not found
            b.zz32(handle);
            let mut c = Compound::new();
            if let Some((dim, pos)) = place {
                c.insert("version", Tag::Byte(1));
                c.insert("dim", Tag::Int(dim));
                c.insert("id", Tag::String(format!("0x{handle:08x}")));
                c.insert("pos", Tag::List(3, pos.iter().map(|&v| Tag::Int(v)).collect()));
                c.insert("status", Tag::Byte(0));
            }
            crate::nbt::write_bedrock_network(&c, b);
        });
    }

    /// A serverbound packet of these features.
    pub(super) fn fx_packet(&mut self, id: u32, r: &mut Reader) -> DResult<()> {
        if id == BLOCK_ACTOR_DATA {
            let pos = [r.zz32()?, r.zz32()?, r.zz32()?];
            let nbt = read_bedrock_nbt(r)?;
            // The block actors a client edits: a sign (both sides' whole text) and a jigsaw
            // block (its editor's fields; the game lets only operators in creative change it).
            if matches!(nbt.str("id"), Some("Sign" | "HangingSign")) {
                let side = |k: &str| nbt.compound(k).and_then(|c| c.str("Text")).unwrap_or("").chars().take(1024).collect::<String>();
                self.game.send(ToGame::Act { id: self.id, act: Act::BedrockSign { pos, front: side("FrontText"), back: side("BackText") } });
            } else if nbt.str("id") == Some("JigsawBlock") {
                let field = |k: &str, default: &str| nbt.str(k).unwrap_or(default).chars().take(256).collect::<String>();
                let request = crate::game::JigsawRequest {
                    name: field("name", "minecraft:empty"),
                    target: field("target", "minecraft:empty"),
                    pool: field("target_pool", "minecraft:empty"),
                    final_state: field("final_state", "minecraft:air"),
                    joint: field("joint", "rollable"),
                    selection_priority: 0,
                    placement_priority: 0,
                };
                self.game.send(ToGame::SetJigsawBlock { id: self.id, pos, request: Box::new(request) });
            }
        } else if id == BOOK_EDIT {
            let (slot, edit) = read_book_edit(r)?;
            self.game.send(ToGame::Act { id: self.id, act: Act::BedrockBook { slot, edit } });
        } else if id == LECTERN_UPDATE {
            // Page, the page count the client believes in, the lectern.
            let page = r.u8()? as i32;
            r.u8()?;
            let pos = [r.zz32()?, r.zz32()?, r.zz32()?];
            if !self.book_turned(pos, page) {
                self.game.send(ToGame::Act { id: self.id, act: Act::LecternPage { pos, page } });
            }
        }
        Ok(())
    }
}

/// A page's text as a client may send it: cut to what a page can hold.
fn page_text(r: &mut Reader) -> DResult<String> {
    use crate::game::blockfx::components::PAGE_CHARS;
    let s = r.str(32767)?;
    Ok(s.chars().take(PAGE_CHARS).collect())
}

/// `BookEdit`: the inventory slot of the book and quill and one change to it.
fn read_book_edit(r: &mut Reader) -> DResult<(i32, crate::game::blockfx::BookEdit)> {
    use crate::game::blockfx::BookEdit;
    let slot = r.zz32()?;
    let edit = match r.uvar()? {
        action @ (0 | 1) => {
            let page = r.zz32()?;
            let text = page_text(r)?;
            r.str(32767)?; // photo name (Education Edition)
            if action == 0 { BookEdit::Replace { page, text } } else { BookEdit::Add { page, text } }
        }
        2 => BookEdit::Delete { page: r.zz32()? },
        3 => BookEdit::Swap { a: r.zz32()?, b: r.zz32()? },
        4 => {
            let title = r.str(32767)?.chars().take(crate::game::blockfx::components::TITLE_CHARS).collect();
            r.str(32767)?; // the author the client names
            r.str(32767)?; // xuid
            BookEdit::Sign { title }
        }
        _ => return Err(DecodeError("unknown book edit")),
    };
    Ok((slot, edit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn book_edits_decode() {
        use crate::game::blockfx::BookEdit;
        // Slot 2, replace page 1 with "hi", no photo.
        let b = [4, 0, 2, 2, b'h', b'i', 0];
        assert_eq!(read_book_edit(&mut Reader::new(&b)).unwrap(), (2, BookEdit::Replace { page: 1, text: "hi".into() }));
        let b = [0, 1, 0, 1, b'a', 0];
        assert_eq!(read_book_edit(&mut Reader::new(&b)).unwrap(), (0, BookEdit::Add { page: 0, text: "a".into() }));
        assert_eq!(read_book_edit(&mut Reader::new(&[0, 2, 6])).unwrap(), (0, BookEdit::Delete { page: 3 }));
        assert_eq!(read_book_edit(&mut Reader::new(&[0, 3, 2, 4])).unwrap(), (0, BookEdit::Swap { a: 1, b: 2 }));
        let b = [16, 4, 1, b'T', 2, b'm', b'e', 1, b'9'];
        assert_eq!(read_book_edit(&mut Reader::new(&b)).unwrap(), (8, BookEdit::Sign { title: "T".into() }));
        assert!(read_book_edit(&mut Reader::new(&[0, 9])).is_err());
    }

    #[test]
    fn bedrock_nbt_round_trips() {
        let mut inner = Compound::new();
        inner.insert("Text", Tag::String("Hello\nworld".into()));
        inner.insert("SignTextColor", Tag::Int(-16777216));
        inner.insert("IgnoreLighting", Tag::Byte(1));
        let mut c = Compound::new();
        c.insert("id", Tag::String("Sign".into()));
        c.insert("x", Tag::Int(-5));
        c.insert("big", Tag::Long(-1234567890123));
        c.insert("f", Tag::Float(1.5));
        c.insert("d", Tag::Double(-2.25));
        c.insert("s", Tag::Short(-3));
        c.insert("FrontText", Tag::Compound(inner));
        c.insert("list", Tag::List(8, vec![Tag::String("a".into()), Tag::String("b".into())]));
        c.insert("ints", Tag::IntArray(vec![1, -2, 3]));
        c.insert("longs", Tag::LongArray(vec![1, -2]));
        c.insert("bytes", Tag::ByteArray(vec![1, 2, 3]));
        let mut out = Vec::new();
        crate::nbt::write_bedrock_network(&c, &mut out);
        let mut r = Reader::new(&out);
        assert_eq!(read_bedrock_nbt(&mut r).unwrap(), c);
        assert_eq!(r.remaining(), 0);
        // Truncated or absurd input is refused, not trusted.
        assert!(read_bedrock_nbt(&mut Reader::new(&out[..out.len() - 3])).is_err());
        assert!(read_bedrock_nbt(&mut Reader::new(&[10, 0, 9, 1, b'l', 1, 0xfe, 0xff, 0xff, 0xff, 0x0f])).is_err());
    }
}
