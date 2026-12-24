//! Chunks for older versions: their blocks and biomes, height maps, block entities and light.

use super::turn::{NOTHING, Turn};
use super::*;
use crate::nbt::{Compound, Tag};
use crate::net::buf::{DResult, DecodeError, Put, Reader};
use crate::world::chunk::bits_for;

/// The values of one container by index, or the one all of them are.
enum Values {
    One(i32),
    Of(Vec<i32>, Vec<u16>),
    /// Each by its own number.
    All(Vec<i32>),
}

/// How a version stores a kind of value in a section.
#[derive(Clone, Copy)]
struct Kind {
    /// What a palette's entry becomes.
    to: fn(&'static Tables, i32) -> i32,
    /// The widest indices into a palette, today and there.
    palette: (u32, u32),
    /// The width of the values themselves, today and there.
    all: (u32, u32),
    /// How many there are, today and there.
    count: (usize, usize),
}

fn unpack(longs: &[u8], bits: u32, count: usize) -> Vec<u32> {
    let per = 64 / bits as usize;
    let mask = (1u64 << bits) - 1;
    let mut out = Vec::with_capacity(count);
    for l in longs.chunks_exact(8) {
        let l = u64::from_be_bytes(l.try_into().unwrap());
        out.extend((0..per.min(count - out.len())).map(|i| (l >> (i as u32 * bits) & mask) as u32));
    }
    out
}

fn pack(values: impl ExactSizeIterator<Item = u64>, bits: u32, b: &mut Vec<u8>) {
    let per = 64 / bits as usize;
    let mut values = values;
    while values.len() > 0 {
        let l = values.by_ref().take(per).enumerate().fold(0, |l, (i, v)| l | v << (i as u32 * bits));
        b.i64_be(l as i64);
    }
}

/// How many longs follow, where the version wants to be told.
fn longs(t: &Tables, bits: u32, count: usize, b: &mut Vec<u8>) {
    if t.protocol < V1_21_5 {
        b.var(if bits == 0 { 0 } else { count.div_ceil(64 / bits as usize) as i32 });
    }
}

/// A container of a section. Its values by today's numbers go to `see`.
fn container(t: &'static Tables, r: &mut Reader, k: Kind, b: &mut Vec<u8>, see: &mut dyn FnMut(i32, usize)) -> DResult<()> {
    let bits = r.u8()? as u32;
    if bits == 0 {
        let v = r.var()?;
        see(v, usize::MAX);
        b.u8(0);
        b.var((k.to)(t, v));
        longs(t, 0, 0, b);
        return Ok(());
    }
    let palette = if bits <= k.palette.0 {
        let n = usize::try_from(r.var()?).map_err(|_| DecodeError("bad palette"))?;
        Some((0..n).map(|_| r.var()).collect::<DResult<Vec<i32>>>()?)
    } else {
        None
    };
    let data = r.take(k.count.0.div_ceil(64 / bits as usize) * 8)?;
    let same_count = k.count.0 == k.count.1;
    if let Some(p) = &palette {
        p.iter().for_each(|&v| see(v, usize::MAX));
        if same_count && bits <= k.palette.1 {
            // Only the palette has other numbers.
            b.u8(bits as u8);
            b.var(p.len() as i32);
            p.iter().for_each(|&v| b.var((k.to)(t, v)));
            longs(t, bits, k.count.1, b);
            b.bytes(data);
            return Ok(());
        }
    }
    let mut values: Vec<i32> = unpack(data, bits, k.count.0).into_iter().map(|i| palette.as_ref().map_or(i as i32, |p| p.get(i as usize).copied().unwrap_or(0))).collect();
    if palette.is_none() {
        values.iter().enumerate().for_each(|(i, &v)| see(v, i));
    }
    if !same_count {
        // Biomes of 4x4x4 blocks: that of the block the client starts from when it works out
        // where they end (`BiomeManager`).
        values = (0..64).map(|i| values[(((i >> 4) * 4 + 2) << 8) | (((i >> 2 & 3) * 4 + 2) << 4) | ((i & 3) * 4 + 2)]).collect();
    }
    values.iter_mut().for_each(|v| *v = (k.to)(t, *v));
    put(t, values, k, b);
    Ok(())
}

fn put(t: &Tables, values: Vec<i32>, k: Kind, b: &mut Vec<u8>) {
    let mut palette = Vec::new();
    let mut index = Vec::with_capacity(values.len());
    let most = 1usize << k.palette.1;
    for &v in &values {
        let i = palette.iter().position(|&p| p == v).unwrap_or_else(|| {
            palette.push(v);
            palette.len() - 1
        });
        if palette.len() > most {
            break;
        }
        index.push(i as u16);
    }
    let v = match palette.len() {
        1 => Values::One(palette[0]),
        n if n <= most => Values::Of(palette, index),
        _ => Values::All(values),
    };
    match v {
        Values::One(v) => {
            b.u8(0);
            b.var(v);
            longs(t, 0, 0, b);
        }
        Values::Of(p, i) => {
            let bits = bits_for(p.len()) as u32;
            b.u8(bits as u8);
            b.var(p.len() as i32);
            p.iter().for_each(|&v| b.var(v));
            longs(t, bits, i.len(), b);
            pack(i.iter().map(|&i| i as u64), bits, b);
        }
        Values::All(l) => {
            b.u8(k.all.1 as u8);
            longs(t, k.all.1, l.len(), b);
            pack(l.iter().map(|&v| v as u64), k.all.1, b);
        }
    }
}

fn states(t: &'static Tables) -> Kind {
    let count = t.states.iter().max().map_or(0, |&n| n as usize + 1);
    let now = bits_for(crate::data::generated::JAVA_STATE_COUNT) as u32;
    Kind { to: |t, n| t.state(n), palette: (8, 8), all: (now, bits_for(count) as u32), count: (4096, 4096) }
}

fn biome_kind(t: &'static Tables) -> Kind {
    let now = crate::data::blocks::registry().biomes.len();
    let count = t.numbers("worldgen/biome").map_or(now, |n| n.back.len());
    let there = t.protocol >= V26_4;
    Kind {
        to: |t, n| t.number("worldgen/biome", n).unwrap_or(0),
        palette: (8, if there { 8 } else { 3 }),
        all: (bits_for(now) as u32, bits_for(count) as u32),
        count: (4096, if there { 4096 } else { 64 }),
    }
}

/// The block state of a bed (every one: beds are only blocks since 26.2).
fn is_bed(n: i32) -> bool {
    use std::sync::OnceLock;
    static BEDS: OnceLock<Vec<bool>> = OnceLock::new();
    let beds = BEDS.get_or_init(|| {
        let reg = crate::data::blocks::registry();
        (0..reg.vanilla_states as usize).map(|s| reg.block_of(s as u16).name.ends_with("_bed")).collect()
    });
    beds.get(n as usize).copied().unwrap_or(false)
}

pub(super) fn chunk(o: &Older, p: &mut Turn) -> DResult<()> {
    let t = p.t;
    p.bytes(8)?;
    // Height maps: a compound before 1.21.5.
    if p.v < V1_21_5 {
        let mut c = Compound::new();
        for _ in 0..p.r.var()? {
            let kind = p.r.var()?;
            let n = p.r.var()?;
            let l = (0..n).map(|_| p.r.i64_be()).collect::<DResult<_>>()?;
            let name = ["WORLD_SURFACE_WG", "WORLD_SURFACE", "OCEAN_FLOOR_WG", "OCEAN_FLOOR", "MOTION_BLOCKING", "MOTION_BLOCKING_NO_LEAVES"].get(kind as usize).ok_or(NOTHING)?;
            c.insert(*name, Tag::LongArray(l));
        }
        nbt(t, &Tag::Compound(c), &mut p.w);
    } else {
        p.list(|p| {
            p.var()?;
            let n = p.var()?;
            p.bytes(n as usize * 8).map(drop)
        })?;
    }
    let n = p.r.var()?;
    let mut r = Reader::new(p.r.take(n as usize)?);
    let mut out = Vec::with_capacity(n as usize + 256);
    let (states, biomes) = (states(t), biome_kind(t));
    // (Position in the chunk packed as below, and height.)
    let mut beds: Vec<(u8, i16)> = Vec::new();
    let bed = (p.v < V26_2).then(|| t.only_there("block_entity_type", "bed")).flatten();
    let mut y = o.min_y;
    while r.remaining() > 0 {
        out.extend_from_slice(r.take(2)?);
        let fluids = r.take(2)?;
        if p.v >= V26_1 {
            out.extend_from_slice(fluids);
        }
        let from = r.peek_rest();
        let mut any = false;
        let mut found = Vec::new();
        container(t, &mut r, states, &mut out, &mut |s, at| {
            if bed.is_some() && is_bed(s) {
                match at {
                    usize::MAX => any = true,
                    _ => found.push(at),
                }
            }
        })?;
        if any {
            // By their place, which the palette did not tell.
            let mut r = Reader::new(from);
            let bits = r.u8()? as u32;
            if bits > 0 {
                let palette = (0..r.var()?).map(|_| r.var()).collect::<DResult<Vec<_>>>()?;
                let data = r.take(4096usize.div_ceil(64 / bits as usize) * 8)?;
                let is: Vec<bool> = palette.iter().map(|&s| is_bed(s)).collect();
                found.extend(unpack(data, bits, 4096).into_iter().enumerate().filter(|(_, i)| is.get(*i as usize) == Some(&true)).map(|(at, _)| at));
            }
        }
        beds.extend(found.into_iter().map(|at| (((at & 15) << 4 | at >> 4 & 15) as u8, (y + (at >> 8) as i32) as i16)));
        container(t, &mut r, biomes, &mut out, &mut |_, _| {})?;
        y += 16;
    }
    p.w.var(out.len() as i32);
    p.w.extend_from_slice(&out);

    // Block entities.
    let n = p.r.var()?;
    let before = std::mem::take(&mut p.w);
    let mut kept = 0;
    for _ in 0..n {
        let place = p.r.take(3)?;
        let kind = p.r.var()?;
        let mut v = crate::game::item::read_nbt(&mut p.r)?;
        let Some(there) = t.number("block_entity_type", kind) else { continue };
        p.w.bytes(place);
        p.w.var(there);
        entity(t, kind, &mut v);
        nbt(t, &v, &mut p.w);
        kept += 1;
    }
    let l = std::mem::replace(&mut p.w, before);
    p.w.var(kept + beds.len() as i32);
    p.w.extend_from_slice(&l);
    for (xz, y) in beds {
        p.w.u8(xz);
        p.w.i16_be(y);
        p.w.var(bed.unwrap_or(0));
        nbt(t, &Tag::Compound(Compound::new()), &mut p.w);
    }
    light(p)
}

/// Light: which sections have some was a list of longs before 26.3.
pub(super) fn light(p: &mut Turn) -> DResult<()> {
    if p.v < V26_3 {
        for _ in 0..4 {
            let n = p.r.var()?;
            let bits = p.r.take(n as usize)?;
            p.w.var(bits.len().div_ceil(8) as i32);
            for l in bits.chunks(8) {
                let mut b = [0; 8];
                b[..l.len()].copy_from_slice(l);
                p.w.i64_be(i64::from_le_bytes(b));
            }
        }
    }
    p.rest();
    Ok(())
}

pub(super) fn biomes(p: &mut Turn) -> DResult<()> {
    let k = biome_kind(p.t);
    p.list(|p| {
        p.bytes(8)?;
        let n = p.r.var()?;
        let mut r = Reader::new(p.r.take(n as usize)?);
        let mut out = Vec::with_capacity(n as usize);
        while r.remaining() > 0 {
            container(p.t, &mut r, k, &mut out, &mut |_, _| {})?;
        }
        p.w.var(out.len() as i32);
        p.w.bytes(&out);
        Ok(())
    })
}

/// What a client draws a block from beside its state (`encode::java_update_tag`).
pub(super) fn entity(t: &'static Tables, kind: i32, v: &mut Tag) {
    let Tag::Compound(c) = v else { return };
    match crate::data::generated::BLOCK_ENTITY_TYPES.get(kind as usize).copied().unwrap_or("") {
        "sign" | "hanging_sign" => {
            for side in ["front_text", "back_text"] {
                let Some(Tag::Compound(s)) = c.get_mut(side) else { continue };
                for k in ["messages", "filtered_messages"] {
                    if let Some(Tag::List(kind, l)) = s.get_mut(k) {
                        l.iter_mut().for_each(|e| *e = items::said(t, std::mem::replace(e, Tag::Byte(0))));
                        *kind = l.first().map_or(0, Tag::id);
                    }
                }
            }
        }
        "campfire" | "shelf" => {
            if let Some(Tag::List(_, l)) = c.get_mut("Items") {
                l.iter_mut().for_each(|e| item(t, e));
            }
        }
        "brushable_block" => {
            if let Some(v) = c.get_mut("item") {
                item(t, v);
            }
        }
        "vault" => {
            if let Some(v) = c.get_mut("shared_data").and_then(|d| if let Tag::Compound(d) = d { d.get_mut("display_item") } else { None }) {
                item(t, v);
            }
        }
        "decorated_pot" => {
            if let Some(v) = c.get_mut("item") {
                item(t, v);
            }
            // The sides by name, with what they are of: a list of names before 26.3.
            if t.protocol < V26_3 {
                if let Some(v) = c.get("sherds").map(|v| sherds(t, v)) {
                    c.insert("sherds", v);
                }
            }
        }
        "mob_spawner" | "trial_spawner" => {
            for k in ["SpawnData", "spawn_data"] {
                if let Some(Tag::Compound(s)) = c.get_mut(k) {
                    if let Some(Tag::Compound(e)) = s.get_mut("entity") {
                        let there = e.str("id").and_then(|id| turn::entity_there(t, crate::data::items::entity_type(id.strip_prefix("minecraft:").unwrap_or(id))));
                        if let Some(n) = there {
                            let id = Tag::String(format!("minecraft:{n}"));
                            e.insert("id", id);
                        }
                    }
                }
            }
        }
        "banner" => {
            if let Some(Tag::List(_, l)) = c.get_mut("patterns") {
                l.retain(|e| {
                    let name = e.as_compound().and_then(|e| e.str("pattern")).unwrap_or("");
                    t.protocol < V1_20_5 || t.knows("banner_pattern", name.strip_prefix("minecraft:").unwrap_or(name))
                });
            }
            name(t, c, "CustomName");
            if t.protocol < V1_20_5 {
                if let Some(v) = c.remove("patterns") {
                    c.insert("Patterns", super::tags::patterns(&v));
                }
            }
        }
        "beacon" => {
            name(t, c, "CustomName");
            if t.protocol < V1_20_2 {
                for (k, then) in [("primary_effect", "Primary"), ("secondary_effect", "Secondary")] {
                    if let Some(n) = c.remove(k).and_then(|v| super::tags::effect(t, v.as_str()?)) {
                        c.insert(then, Tag::Int(n));
                    }
                }
            }
        }
        "skull" => {
            name(t, c, "custom_name");
            if t.protocol < V1_20_5 {
                if let Some(v) = c.remove("profile") {
                    c.insert("SkullOwner", super::tags::owner(&v));
                }
            }
        }
        _ => {}
    }
}

/// The sides of a pot, by what each is of.
pub(super) fn sherds(t: &'static Tables, v: &Tag) -> Tag {
    let Tag::Compound(s) = v else { return v.clone() };
    let l = ["back", "left", "right", "front"].map(|side| {
        let n = s.get(side).and_then(|v| v.as_str().or_else(|| v.as_compound().and_then(|c| c.str("id")))).unwrap_or("minecraft:brick");
        Tag::String(turn::item_there(t, n))
    });
    Tag::List(8, l.to_vec())
}

fn name(t: &'static Tables, c: &mut Compound, k: &str) {
    if let Some(v) = c.remove(k) {
        c.insert(k, items::said(t, v));
    }
}

/// An item inside a block: its place in there stays.
fn item(t: &'static Tables, v: &mut Tag) {
    let Tag::Compound(c) = v else { return };
    let s = crate::game::ItemStack::from_nbt(c);
    if s.is_empty() {
        return;
    }
    let mut o = if t.protocol < V1_20_5 { super::tags::inner(t, &s) } else { items::saved(t, &s) };
    if let Some(slot) = c.remove("Slot") {
        o.insert("Slot", slot);
    }
    *c = o;
}
