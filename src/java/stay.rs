//! The Nether without a loading screen, if a plugin or a data pack asks for it: a file
//! `data/<namespace>/dimension_crossing/<name>.json` with `{"between": ["minecraft:overworld",
//! "minecraft:the_nether"], "loading_screen": false}`. It is read as the server starts, since clients are
//! told of biomes as they join.
//!
//! A Java client puts its loading screen up at every respawn packet, and there is no other word
//! for "you are in another dimension". But the Nether fits into the heights of the Overworld. So
//! a client that stays is not told that it went anywhere: it is shown the Nether's land in the
//! level it has. What gives the Nether its look is told by its biomes, which can say nearly all
//! that a dimension can (`biome`), and three packets are worded by the heights of the
//! level: chunks, their light and their biomes (`Fit`).
//!
//! The connection's half is in `conn/stay.rs`.

use super::packets::cb;
use crate::data;
use crate::net::buf::{DResult, Put, Reader};
use crate::world::dim::Dim;
use serde_json::{Value, json};
use std::sync::OnceLock;

pub const FOLDER: &str = "dimension_crossing";

/// Whether somebody asks for it.
pub fn wanted() -> bool {
    static W: OnceLock<bool> = OnceLock::new();
    *W.get_or_init(|| {
        data::start_files::entries(FOLDER).fold(false, |any, (id, v)| {
            let asks = asks(&v);
            if let Err(e) = &asks {
                log::warn!("the crossing {id} is left out: {e}");
            }
            any | asks.unwrap_or(false)
        })
    })
}

/// Whether a file wants no loading screen on the way to the Nether and back, the only way that can go without.
/// (By names alone: it is read before there are any worlds.)
fn asks(v: &Value) -> Result<bool, &'static str> {
    let ends: Vec<&str> = v.get("between").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(|d| d.strip_prefix("minecraft:").unwrap_or(d)).collect();
    let screen = v.get("loading_screen").and_then(Value::as_bool).ok_or("it needs `loading_screen`, true or false")?;
    match ends[..] {
        ["overworld", "the_nether"] | ["the_nether", "overworld"] => Ok(!screen),
        [_, _] if screen => Ok(false),
        [_, _] => Err("only the way between minecraft:overworld and minecraft:the_nether can do without a loading screen"),
        _ => Err("it needs `between`, the names of two dimensions"),
    }
}

/// The dimension a client that stays takes this one for.
pub fn shown_as(d: Dim) -> Dim {
    if d == Dim::Nether && Fit::new(d, Dim::Overworld).is_some() { Dim::Overworld } else { d }
}

/// Words the packets that go by the heights of `Dim` for a client that takes it for another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fit {
    /// Sections the client's level has below and above.
    below: usize,
    above: usize,
    /// The sections in between.
    sections: usize,
    /// The bits of a height, here and there.
    bits: (u32, u32),
    /// The biome of the space around, by the client's number.
    biome: u32,
}

impl Fit {
    /// None: `there` does not hold all of `dim`.
    pub fn new(dim: Dim, there: Dim) -> Option<Fit> {
        let (a, b) = (dim.section_range(), there.section_range());
        if dim == there || dim.has_skylight() || a.start < b.start || a.end > b.end {
            return None;
        }
        let biome = data::java_registry("worldgen/biome").iter().position(|n| *n == "nether_wastes").unwrap_or(0) as u32;
        Some(Fit { below: a.start - b.start, above: b.end - a.end, sections: a.len(), bits: (dim.heightmap_bits() as u32, there.heightmap_bits() as u32), biome })
    }

    /// Whether this packet has to be worded anew.
    #[inline]
    pub fn turns(body: &[u8]) -> bool {
        // (Each of these numbers takes one byte.)
        body.first().is_some_and(|&id| matches!(id as i32, cb::LEVEL_CHUNK_WITH_LIGHT | cb::LIGHT_UPDATE | cb::CHUNKS_BIOMES))
    }

    pub fn turn(&self, body: &[u8]) -> DResult<Vec<u8>> {
        let mut r = Reader::new(body);
        let mut out = Vec::with_capacity(body.len() + 128);
        let id = r.var()?;
        out.var(id);
        match id {
            cb::LEVEL_CHUNK_WITH_LIGHT => {
                out.bytes(r.take(8)?);
                self.land(&mut r, &mut out)?;
                self.light(&mut r, &mut out)?;
            }
            cb::LIGHT_UPDATE => {
                out.var(r.var()?);
                out.var(r.var()?);
                self.light(&mut r, &mut out)?;
            }
            cb::CHUNKS_BIOMES => {
                let n = r.uvar()?;
                out.uvar(n);
                for _ in 0..n {
                    out.bytes(r.take(8)?);
                    let len = r.uvar()? as usize;
                    let own = r.take(len)?;
                    let mut all = Vec::with_capacity(len + 32);
                    (0..self.below).for_each(|_| self.one_biome(&mut all));
                    all.bytes(own);
                    (0..self.above).for_each(|_| self.one_biome(&mut all));
                    out.uvar(all.len() as u32);
                    out.bytes(&all);
                }
            }
            _ => {}
        }
        out.bytes(r.rest());
        Ok(out)
    }

    fn one_biome(&self, out: &mut Vec<u8>) {
        out.u8(0);
        out.uvar(self.biome);
    }

    /// Heightmaps, sections and block entities.
    fn land(&self, r: &mut Reader, out: &mut Vec<u8>) -> DResult<()> {
        let maps = r.uvar()?;
        out.uvar(maps);
        for _ in 0..maps {
            out.var(r.var()?);
            let mut longs = Vec::new();
            for _ in 0..r.uvar()? {
                longs.push(r.i64_be()? as u64);
            }
            let (bits, to) = self.bits;
            let (each, each_to) = (64 / bits as usize, 64 / to as usize);
            let mut turned = vec![0u64; 256usize.div_ceil(each_to)];
            for i in 0..256 {
                let h = longs.get(i / each).copied().unwrap_or(0) >> (i % each * bits as usize) & ((1 << bits) - 1);
                turned[i / each_to] |= (h + self.below as u64 * 16) << (i % each_to * to as usize);
            }
            out.uvar(turned.len() as u32);
            turned.iter().for_each(|&l| out.i64_be(l as i64));
        }
        let len = r.uvar()? as usize;
        let own = r.take(len)?;
        let mut empty = Vec::new();
        empty.i16_be(0);
        empty.i16_be(0);
        // (Air.)
        empty.u8(0);
        empty.uvar(0);
        self.one_biome(&mut empty);
        out.uvar((len + empty.len() * (self.below + self.above)) as u32);
        (0..self.below).for_each(|_| out.bytes(&empty));
        out.bytes(own);
        (0..self.above).for_each(|_| out.bytes(&empty));
        // Block entities, whose heights are the world's.
        let n = r.uvar()?;
        out.uvar(n);
        for _ in 0..n {
            out.bytes(r.take(3)?);
            out.var(r.var()?);
            let rest = r.peek_rest();
            let used = crate::nbt::read_network(rest).map_or(rest.len(), |(_, used)| used);
            out.bytes(r.take(used)?);
        }
        Ok(())
    }

    /// The light: masks count sections from the bottom, one below the lowest first. The sky
    /// gives none, which has to be said: the client would take the space up there for bright.
    fn light(&self, r: &mut Reader, out: &mut Vec<u8>) -> DResult<()> {
        let mut mask = || -> DResult<Vec<usize>> {
            let n = r.uvar()? as usize;
            let bytes = r.take(n)?;
            Ok((0..n * 8).filter(|i| bytes[i / 8] >> (i % 8) & 1 != 0).collect())
        };
        let (_sky, lit, _dark_sky, _dark) = (mask()?, mask()?, mask()?, mask()?);
        let all = self.below + self.sections + self.above + 2;
        let lit_there: Vec<usize> = lit.iter().map(|i| i + self.below).collect();
        write_mask(out, std::iter::empty());
        write_mask(out, lit_there.iter().copied());
        write_mask(out, 0..all);
        write_mask(out, (0..all).filter(|i| !lit_there.contains(i)));
        for _ in 0..r.uvar()? {
            let n = r.uvar()? as usize;
            r.skip(n)?;
        }
        out.uvar(0);
        let n = r.uvar()?;
        out.uvar(n);
        for _ in 0..n {
            let len = r.uvar()?;
            out.uvar(len);
            out.bytes(r.take(len as usize)?);
        }
        Ok(())
    }
}

/// A BitSet: its bytes, the lowest first, without the empty ones at the end.
fn write_mask(out: &mut Vec<u8>, set: impl Iterator<Item = usize>) {
    let mut bytes = Vec::new();
    for i in set {
        if bytes.len() <= i / 8 {
            bytes.resize(i / 8 + 1, 0u8);
        }
        bytes[i / 8] |= 1 << (i % 8);
    }
    out.uvar(bytes.len() as u32);
    out.bytes(&bytes);
}

/// The biomes that look like the Nether wherever they are (with full names).
pub fn biomes() -> Vec<String> {
    data::start_files::tag_ids("worldgen/biome", "#minecraft:is_nether").unwrap_or_default().iter().map(|id| data::start_files::full(id)).collect()
}

/// Has a biome of the Nether say itself what else its dimension says: its light and its fog.
/// What the biome says already stays.
pub fn biome(json: &mut Value) {
    let nether = &crate::world::dimtype::get(Dim::Nether).json;
    let Some(o) = json.as_object_mut() else { return };
    let Some(own) = o.entry("attributes").or_insert_with(|| json!({})).as_object_mut() else { return };
    let named = |k: &str| if k.contains(':') { k.to_string() } else { format!("minecraft:{k}") };
    let own_names: Vec<String> = own.keys().map(|k| named(k)).collect();
    let mut say = |k: String, v: Value| {
        if !own_names.contains(&k) {
            own.insert(k, v);
        }
    };
    for (k, v) in nether.get("attributes").and_then(Value::as_object).into_iter().flatten() {
        // (Those can only be a dimension's: `EnvironmentAttribute.notPositional`.)
        if !matches!(named(k).as_str(), "minecraft:gameplay/sky_light_level" | "minecraft:gameplay/fast_lava") {
            say(named(k), v.clone());
        }
    }
    // What the Overworld has and the Nether has not. (Its day would darken the fog and the sky:
    // whoever stays has noon there, `conn/stay.rs`.) The sky's black goes into the fog a little, as
    // it does in the Nether, and the sky itself is all fog.
    for (k, v) in [("sky_color", json!("#000000")), ("sky_fog_end_distance", json!(1.0)), ("cloud_color", json!("#00000000")), ("has_sky_occluder", json!(false))] {
        say(format!("minecraft:visual/{k}"), v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::chunk::Chunk;
    use crate::world::encode;

    fn fit() -> Fit {
        Fit::new(Dim::Nether, Dim::Overworld).expect("the Nether fits")
    }

    #[test]
    fn a_file_asks_for_it() {
        let file = |a: &str, b: &str, screen: bool| asks(&json!({ "between": [a, b], "loading_screen": screen }));
        assert_eq!(file("minecraft:overworld", "minecraft:the_nether", false), Ok(true));
        assert_eq!(file("minecraft:the_nether", "minecraft:overworld", false), Ok(true));
        assert_eq!(file("minecraft:the_nether", "minecraft:overworld", true), Ok(false));
        assert!(file("minecraft:the_end", "minecraft:overworld", false).is_err());
        assert!(file("minecraft:overworld", "minecraft:overworld", false).is_err());
        assert!(asks(&json!({ "loading_screen": false })).is_err() && asks(&json!({})).is_err());
    }

    #[test]
    fn only_the_nether_is_shown_as_another() {
        assert_eq!(shown_as(Dim::Nether), Dim::Overworld);
        assert_eq!(shown_as(Dim::Overworld), Dim::Overworld);
        assert_eq!(shown_as(Dim::End), Dim::End);
        let f = fit();
        assert_eq!((f.below, f.sections, f.above), (4, 16, 4));
    }

    /// A chunk of the Nether as the Overworld's client reads it: nothing is left over, and all
    /// is where it was.
    #[test]
    fn a_chunk_of_the_nether_fits_the_overworld() {
        let mut c = Chunk::empty_in(0, Dim::Nether);
        c.set(3, 40 - crate::world::min_y(), 5, 1);
        let tail = encode::java_tail(&c);
        let mut body = vec![cb::LEVEL_CHUNK_WITH_LIGHT as u8];
        body.extend([0, 0, 0, 7, 0, 0, 0, 9]);
        body.extend_from_slice(&tail);
        let out = fit().turn(&body).unwrap();
        let mut r = Reader::new(&out);
        assert_eq!(r.var().unwrap(), cb::LEVEL_CHUNK_WITH_LIGHT);
        assert_eq!((r.i32_be().unwrap(), r.i32_be().unwrap()), (7, 9));
        for _ in 0..r.uvar().unwrap() {
            r.var().unwrap();
            let longs: Vec<i64> = (0..r.uvar().unwrap()).map(|_| r.i64_be().unwrap()).collect();
            assert_eq!(longs.len(), 37);
            // Column 3, 5 is the 83rd height, of nine bits each: one above the block, counted
            // from 64 below.
            let h = longs[83 / 7] as u64 >> (83 % 7 * 9) & 511;
            assert_eq!(h, 40 + 1 + 64);
            assert_eq!(longs[0] as u64 & 511, 64);
        }
        let len = r.uvar().unwrap() as usize;
        let mut s = Reader::new(r.take(len).unwrap());
        let mut blocks = Vec::new();
        while s.remaining() > 0 {
            blocks.push(s.i16_be().unwrap());
            s.i16_be().unwrap();
            for of in [4096usize, 4096] {
                let bits = s.u8().unwrap() as usize;
                if bits == 0 {
                    s.uvar().unwrap();
                } else {
                    for _ in 0..s.uvar().unwrap() {
                        s.uvar().unwrap();
                    }
                    s.skip(of.div_ceil(64 / bits) * 8).unwrap();
                }
            }
        }
        assert_eq!(blocks.len(), 24);
        assert_eq!(blocks.iter().position(|&n| n == 1), Some(4 + 2));
        assert_eq!(r.uvar().unwrap(), 0);
        // No light of the sky, said for all 26 sections.
        assert_eq!(r.uvar().unwrap(), 0);
        let n = r.uvar().unwrap() as usize;
        r.skip(n).unwrap();
        assert_eq!(r.uvar().unwrap(), 4);
        assert_eq!(r.take(4).unwrap(), [255, 255, 255, 3]);
    }

    #[test]
    fn biomes_of_the_nether_say_its_light() {
        let mut j = json!({ "attributes": { "minecraft:visual/fog_color": "#112233" } });
        biome(&mut j);
        let a = &j["attributes"];
        assert_eq!(a["minecraft:visual/fog_color"], "#112233");
        assert_eq!(a["minecraft:visual/sky_color"], "#000000");
        assert_eq!(a["minecraft:visual/sky_light_factor"], 0.0);
        assert_eq!(a["minecraft:visual/ambient_light_color"], "#302821");
        assert!(a.get("minecraft:gameplay/fast_lava").is_none());
        assert!(biomes().contains(&"minecraft:nether_wastes".to_string()));
    }
}
