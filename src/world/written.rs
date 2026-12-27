//! A chunk's sections as region files have them, written straight to bytes.
//!
//! Sections are nearly all of a saved chunk: 100 KB of block numbers and light, and the names
//! of a few hundred palette entries. As `Tag`s that is thousands of strings and lists, made
//! only to be written out and dropped. What else a chunk holds is little, and other parts of
//! the server add to it before it is saved, so that stays a [`Compound`]
//! ([`Chunk::frame_nbt`]).

use super::chunk::{Blocks, Chunk, Inside, Light, Packed, bits_for, min_section};
use super::missing;
use crate::data::blocks::registry;
use crate::nbt::{self, Compound, Tag};
use std::borrow::Cow;


/// Where the sections go among the rest of a chunk.
pub(super) const SECTIONS: &str = "sections";

// The tag types.
const BYTE: u8 = 1;
const INT: u8 = 3;
const BYTES: u8 = 7;
const STRING: u8 = 8;
const LIST: u8 = 9;
const COMPOUND: u8 = 10;
const LONGS: u8 = 12;

fn name(out: &mut Vec<u8>, kind: u8, name: &str) {
    out.push(kind);
    nbt::put_str(out, name);
}

fn size(out: &mut Vec<u8>, n: usize) {
    out.extend_from_slice(&(n as i32).to_be_bytes());
}

/// `minecraft:` and the name, unless it has a namespace already.
fn full_id(out: &mut Vec<u8>, id: &str) {
    if id.contains(':') {
        return nbt::put_str(out, id);
    }
    const SPACE: &[u8] = b"minecraft:";
    out.extend_from_slice(&((SPACE.len() + id.len()) as u16).to_be_bytes());
    out.extend_from_slice(SPACE);
    out.extend_from_slice(id.as_bytes());
}

/// A list of so many scheduled ticks, each of which `one_tick` writes.
pub(super) fn tick_list(out: &mut Vec<u8>, key: &str, ticks: usize) {
    name(out, LIST, key);
    out.push(if ticks == 0 { 0 } else { COMPOUND });
    size(out, ticks);
}

/// One of them: what is to act (without `minecraft:` or with a namespace), and its numbers.
pub(super) fn one_tick(out: &mut Vec<u8>, id: &str, numbers: [(&str, i32); 5]) {
    name(out, STRING, "i");
    full_id(out, id);
    for (k, v) in numbers {
        name(out, INT, k);
        out.extend_from_slice(&v.to_be_bytes());
    }
    out.push(0);
}

/// What `chunk::state_nbt` is, written.
fn state(out: &mut Vec<u8>, s: u16) {
    let r = registry();
    let b = r.block_of(s);
    name(out, STRING, "id");
    full_id(out, b.name);
    if s != b.default && !b.props.is_empty() {
        name(out, COMPOUND, "properties");
        for (k, v) in r.props(s) {
            name(out, STRING, k);
            nbt::put_str(out, v);
        }
        out.push(0);
    }
    out.push(0);
}

/// Values of so many bits as the longs of vanilla's layout.
pub(super) fn longs(out: &mut Vec<u8>, bits: u8, values: &[u16]) {
    // (For the usual widths the compiler gets to see how many values a word has.)
    #[inline(always)]
    fn words(out: &mut Vec<u8>, bits: usize, values: &[u16]) {
        let per = 64 / bits;
        let n = values.len().div_ceil(per);
        size(out, n);
        let at = out.len();
        out.resize(at + n * 8, 0);
        for (o, c) in out[at..].as_chunks_mut::<8>().0.iter_mut().zip(values.chunks(per)) {
            let mut w = 0u64;
            for (i, &v) in c.iter().enumerate() {
                w |= (v as u64) << (i * bits);
            }
            *o = w.to_be_bytes();
        }
    }
    match bits {
        1 => words(out, 1, values),
        2 => words(out, 2, values),
        4 => words(out, 4, values),
        5 => words(out, 5, values),
        6 => words(out, 6, values),
        9 => words(out, 9, values),
        b => words(out, b as usize, values),
    }
}

/// Whether each of the first `n` values is there.
fn all_used(rows: &[u64; 256], n: usize) -> bool {
    let (mut used, all, mut last) = (0u32, (1 << n) - 1, None);
    for &row in rows {
        if last.replace(row) != Some(row) {
            for i in 0..16 {
                used |= 1 << (row >> (i * 4) & 15);
            }
            if used == all {
                return true;
            }
        }
    }
    false
}

/// Blocks or biomes that can be written as they are laid out, or nearly: the palette, and rows
/// of four bits. Nothing in the palette is without a use.
fn as_it_is(b: &Blocks) -> Option<(&[u16], Cow<'_, [u64; 256]>)> {
    let Inside::Many(palette, idx) = b.look() else { return None };
    let rows = idx.rows()?;
    (palette.len() > 1 && palette.len() <= 16 && all_used(&rows, palette.len())).then_some((palette, rows))
}

/// The same as longs, if so many bits divide a row.
fn row_longs(out: &mut Vec<u8>, bits: u8, rows: &[u64; 256]) {
    size(out, 64 * bits as usize);
    let at = out.len();
    out.resize(at + 512 * bits as usize, 0);
    let mut to = out[at..].as_chunks_mut::<8>().0.iter_mut();
    Packed::narrow(bits, rows, |w| *to.next().expect("room for all") = w.to_be_bytes());
}

/// The palette entries' bytes are the same in every section: the first is copied.
#[derive(Default)]
struct States(Vec<(u16, u32, u32)>);

impl States {
    fn put(&mut self, out: &mut Vec<u8>, s: u16) {
        if let Some(&(_, from, to)) = self.0.iter().find(|k| k.0 == s) {
            return out.extend_from_within(from as usize..to as usize);
        }
        let from = out.len() as u32;
        state(out, s);
        self.0.push((s, from, out.len() as u32));
    }
}

fn palette(out: &mut Vec<u8>, kind: u8, entries: usize) {
    name(out, LIST, "palette");
    out.push(kind);
    size(out, entries);
}

fn write_biomes(out: &mut Vec<u8>, biomes: &Blocks, all: &mut [u16; 4096]) {
    let r = registry();
    let write = |out: &mut Vec<u8>, pal: &[u16]| {
        palette(out, STRING, pal.len());
        pal.iter().for_each(|&b| full_id(out, r.biomes[b as usize].0));
        if pal.len() > 1 {
            name(out, LONGS, "data");
        }
        bits_for(pal.len())
    };
    match as_it_is(biomes) {
        // (Three bits do not divide a row.)
        Some((pal, rows)) if bits_for(pal.len()) != 3 => {
            let bits = write(out, pal);
            row_longs(out, bits, &rows);
        }
        _ => {
            let (pal, one) = biomes.compact_into(all);
            let bits = write(out, &pal);
            if !one {
                longs(out, bits, all);
            }
        }
    }
}

impl Chunk {
    /// The chunk as a region file has it: `frame` is [`Chunk::frame_nbt`] and what others have
    /// added to it. `more` writes further entries.
    pub fn write_nbt(&self, frame: &Compound, out: &mut Vec<u8>, more: impl FnOnce(&mut Vec<u8>)) {
        out.push(COMPOUND);
        nbt::put_str(out, "");
        for (k, v) in &frame.0 {
            if k == SECTIONS {
                self.write_sections(out);
            } else {
                nbt::put_named(out, k, v);
            }
        }
        more(out);
        out.push(0);
    }

    fn write_blocks(&self, out: &mut Vec<u8>, si: usize, states: &mut States, all: &mut [u16; 4096]) {
        let blocks = &self.sections[si].blocks;
        let strange = self.missing.as_ref().filter(|m| m.of(si).next().is_some());
        if strange.is_none()
            && let Some((pal, rows)) = as_it_is(blocks)
        {
            palette(out, COMPOUND, pal.len());
            pal.iter().for_each(|&s| states.put(out, s));
            name(out, LONGS, "data");
            return row_longs(out, 4, &rows);
        }
        let (pal, mut one) = blocks.compact_into(all);
        // The entries nobody here knows, behind the others.
        let mut others: Vec<&Tag> = Vec::new();
        for (i, was) in strange.iter().flat_map(|m| m.of(si)) {
            // (Something else may have been put there since.)
            if blocks.get(i) == missing::STAND_IN {
                let k = others.iter().position(|t| *t == was).unwrap_or_else(|| {
                    others.push(was);
                    others.len() - 1
                });
                if one {
                    (*all, one) = ([0; 4096], false);
                }
                all[i] = (pal.len() + k) as u16;
            }
        }
        let entries = pal.len() + others.len();
        palette(out, COMPOUND, entries);
        pal.iter().for_each(|&s| states.put(out, s));
        others.iter().for_each(|t| nbt::put_payload(out, t));
        if !one {
            name(out, LONGS, "data");
            longs(out, bits_for(entries).max(4), all);
        }
    }

    fn write_sections(&self, out: &mut Vec<u8>) {
        let dim = self.dim;
        let mut states = States::default();
        let mut all = [0; 4096];
        name(out, LIST, SECTIONS);
        out.push(COMPOUND);
        // As vanilla, without the sky light that whoever reads it works out: that of the lowest
        // layer above, 15 at the top. Most sections are open sky or dark rock.
        let left_out = |li: usize| {
            let above = self.sky.get(li + 1).map_or(Some(15), Light::lowest_layer);
            self.sky[li].uniform().is_some_and(|l| above == Some(l))
        };
        // (As vanilla: beside the blocks only if there is light to keep.)
        let kept = |li: usize| {
            let (blocks, light) = (li.checked_sub(1).is_some_and(|si| dim.section_range().contains(&si)), self.block_light[li].uniform() != Some(0));
            (blocks || light || dim.has_skylight() && !left_out(li)).then_some(li)
        };
        size(out, dim.light_range().filter_map(kept).count());
        for li in dim.light_range().filter_map(kept) {
            name(out, BYTE, "Y");
            out.push((li as i32 - 1 + min_section()) as u8);
            if let Some(si) = li.checked_sub(1).filter(|si| dim.section_range().contains(si)) {
                let sec = &self.sections[si];
                name(out, COMPOUND, "block_states");
                self.write_blocks(out, si, &mut states, &mut all);
                out.push(0);
                name(out, COMPOUND, "biomes");
                write_biomes(out, &sec.biomes, &mut all);
                out.push(0);
            }
            if self.block_light[li].uniform() != Some(0) {
                name(out, BYTES, "BlockLight");
                size(out, 2048);
                self.block_light[li].write(out);
            }
            if dim.has_skylight() && !left_out(li) {
                name(out, BYTES, "SkyLight");
                size(out, 2048);
                self.sky[li].write(out);
            }
            out.push(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::dim::Dim;

    /// The values of a palette container as saved, read the plain way: vanilla's layout, and
    /// nothing in the palette twice or without a use.
    fn values(c: &Compound, least_bits: u8) -> Vec<&Tag> {
        let pal = c.list("palette").unwrap();
        assert!(pal.iter().enumerate().all(|(i, t)| !pal[..i].contains(t)));
        let Some(data) = c.long_array("data") else {
            assert_eq!(pal.len(), 1);
            return vec![&pal[0]; 4096];
        };
        let bits = bits_for(pal.len()).max(least_bits) as usize;
        assert_eq!(data.len(), 4096usize.div_ceil(64 / bits));
        let at: Vec<usize> = (0..4096).map(|i| (data[i / (64 / bits)] as u64 >> (i % (64 / bits) * bits)) as usize & ((1 << bits) - 1)).collect();
        assert!((0..pal.len()).all(|p| at.contains(&p)));
        at.iter().map(|&p| &pal[p]).collect()
    }

    /// Lumps of so many kinds, as land has them.
    fn lumps(rng: &mut fastrand::Rng, kinds: usize) -> Vec<usize> {
        let size = [1, 2, 4, 16][rng.usize(..4)];
        let some: Vec<usize> = (0..64).map(|_| rng.usize(..kinds)).collect();
        let at = |i: usize| some[((i & 15) / size * 7 + (i >> 8) / size * 13 + (i >> 4 & 15) / size * 29) % 64];
        (0..4096).map(|i| if rng.u8(..50) == 0 { rng.usize(..kinds) } else { at(i) }).collect()
    }

    /// Whatever a chunk holds, and however it is laid out in memory, it is saved in vanilla's
    /// form and read back the same.
    #[test]
    fn chunks_are_written_as_they_are() {
        let r = registry();
        let mut rng = fastrand::Rng::with_seed(11);
        for round in 0..30 {
            let dim = [Dim::Overworld, Dim::Nether, Dim::End][round % 3];
            let mut c = Chunk::empty_in(r.biome("plains").unwrap(), dim);
            let mut before = Vec::new();
            for si in dim.section_range() {
                let kinds = [1, 2, 3, 4, 5, 15, 16, 17, 40, 300][rng.usize(..10)];
                let states: Vec<u16> = (0..kinds).map(|_| rng.u16(..r.info.len() as u16)).collect();
                let blocks: Vec<u16> = lumps(&mut rng, kinds).into_iter().map(|k| states[k]).collect();
                let kinds = [1, 1, 2, 3, 4, 5, 9, 20][rng.usize(..8)];
                let biomes: Vec<u16> = lumps(&mut rng, kinds).into_iter().map(|k| k as u16).collect();
                let s = &mut c.sections[si];
                for i in 0..4096 {
                    s.blocks.set(i, blocks[i], super::super::chunk::BLOCK_MIN_BITS);
                    s.biomes.set(i, biomes[i], 1);
                }
                s.recount();
                before.push((blocks, biomes));
            }
            for li in dim.light_range() {
                for (light, there) in [(&mut c.sky[li], dim.has_skylight()), (&mut c.block_light[li], true)] {
                    let kinds = [1, 1, 2, 16][rng.usize(..4)];
                    let one = [0, 0, 15, 15, 7][rng.usize(..5)];
                    if there {
                        *light = Light::one(one);
                        if kinds > 1 {
                            lumps(&mut rng, kinds).into_iter().enumerate().for_each(|(i, v)| light.set(i, v as u8));
                        }
                    }
                }
            }
            if round % 2 == 1 {
                c.settle(None);
            }
            let tags = c.to_nbt(3, -4);
            let sections = tags.list("sections").unwrap();
            let lit = |s: &&Tag| s.as_compound().is_some_and(|s| s.0.len() > 1);
            assert!(sections.iter().all(|s| lit(&s)) && dim.section_range().len() <= sections.len(), "round {round}");
            for (si, (blocks, biomes)) in dim.section_range().zip(&before) {
                let s = sections.iter().filter_map(Tag::as_compound).find(|s| s.int("Y") == Some((si as i32 + min_section()) as i64)).unwrap();
                let saved = values(s.compound("block_states").unwrap(), 4);
                assert!(saved.iter().zip(blocks).all(|(t, &b)| **t == Tag::Compound(super::super::chunk::state_nbt(b))), "round {round}");
                let saved = values(s.compound("biomes").unwrap(), 0);
                assert!(saved.iter().zip(biomes).all(|(t, &b)| t.as_str() == Some(&crate::data::start_files::full(r.biomes[b as usize].0))), "round {round}");
            }
            let back = Chunk::from_nbt_in(&tags, dim).unwrap();
            // Straight from the bytes it is the same, whatever else is there.
            let mut bytes = Vec::new();
            c.write_nbt(&c.frame_nbt(3, -4), &mut bytes, |_| {});
            let (rest, sections) = super::super::read::chunk(&bytes).unwrap();
            let mut straight = Chunk::read(&rest, &sections, dim).unwrap();
            straight.take_extra(rest);
            assert!(straight.to_nbt(3, -4) == back.to_nbt(3, -4), "round {round}");
            // Cut short it is an error, and with a wrong byte anything but a panic.
            assert!(super::super::read::chunk(&bytes[..rng.usize(..bytes.len())]).is_err());
            for _ in 0..20 {
                let mut bad = bytes.clone();
                let at = rng.usize(..bad.len());
                bad[at] = rng.u8(..);
                if let Ok((rest, sections)) = super::super::read::chunk(&bad) {
                    let tags = crate::nbt::read_root(&bad).unwrap();
                    let (a, b) = (Chunk::read(&rest, &sections, dim), Chunk::read_nbt(&tags, dim));
                    assert_eq!(a.as_ref().err(), b.as_ref().err());
                    if let (Ok(a), Ok(b)) = (a, b) {
                        assert!(a.to_nbt(3, -4) == b.to_nbt(3, -4), "round {round}: byte {at} is {}", bad[at]);
                    }
                }
            }
            for si in dim.section_range() {
                let (a, b) = (&c.sections[si], &back.sections[si]);
                assert!((0..4096).all(|i| a.blocks.get(i) == b.blocks.get(i) && a.biomes.get(i) == b.biomes.get(i)), "round {round}");
                assert_eq!((a.non_air, a.fluids, a.ticking), (b.non_air, b.fluids, b.ticking));
            }
            for li in dim.light_range() {
                assert!(c.sky[li].levels() == back.sky[li].levels(), "round {round}: sky light {li}");
                assert!(c.block_light[li].levels() == back.block_light[li].levels(), "round {round}: block light {li}");
            }
        }
    }

    /// Light that follows from what is above it is left out, and a chunk with none left (open
    /// sky all through) is not taken for one without light.
    #[test]
    fn light_that_follows_is_left_out() {
        let written = |c: &Chunk| {
            let tags = c.to_nbt(0, 0);
            let n = tags.list("sections").unwrap().iter().filter(|s| s.as_compound().unwrap().get("SkyLight").is_some()).count();
            (n, Chunk::from_nbt(&tags).unwrap())
        };
        let mut c = Chunk::empty(0);
        let (n, back) = written(&c);
        assert_eq!(n, 0);
        assert!(back.sky.iter().all(|l| l.uniform() == Some(15)));
        // Dark from the middle of section 9 down, but for one block in section 3.
        (0..9).for_each(|li| c.sky[li] = Light::one(0));
        (0..2048).for_each(|i| c.sky[9].set(i, 0));
        c.sky[3].set(777, 4);
        let (n, back) = written(&c);
        assert_eq!(n, 2);
        assert!(c.sky.iter().zip(back.sky.iter()).all(|(a, b)| a.levels() == b.levels()));
        // Twilight without a gradient over the dark: all but the dark's own follows.
        c.sky[3] = Light::one(6);
        let (n, back) = written(&c);
        assert_eq!(n, 3);
        assert!(c.sky.iter().zip(back.sky.iter()).all(|(a, b)| a.levels() == b.levels()));
    }
}
