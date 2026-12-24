//! The formats of Java's programs since 1.13, which call blocks by name.

use super::{Building, NONE, block, empty, listed, old, three, whole};
use crate::nbt::{Compound, Tag};

/// What the first Sponge schematics were written by: they do not say it.
const FIRST_SPONGE: i32 = 1631;

fn version(c: &Compound, key: &str, without: i32) -> i32 {
    c.int(key).map_or(without, |v| v as i32)
}

fn text(c: Option<&Compound>, key: &str) -> String {
    c.and_then(|c| c.str(key)).unwrap_or("").to_string()
}

/// Lengths are numbers without a sign in two bytes.
fn length(c: &Compound, key: &str) -> Result<u32, String> {
    c.int(key).map(|v| if v < 0 { v as u16 as u32 } else { v as u32 }).ok_or_else(|| format!("the file does not say its {key}"))
}

/// Sponge's schematics (`.schem`), versions 1 to 3.
pub fn sponge(c: &Compound) -> Result<Building, String> {
    let format = c.int("Version").unwrap_or(1);
    if !(1..=3).contains(&format) {
        return Err(format!("this is version {format} of its format: 1 to 3 are known here"));
    }
    let from = version(c, "DataVersion", FIRST_SPONGE);
    let mut b = empty([length(c, "Width")?, length(c, "Height")?, length(c, "Length")?])?;
    // (Version 3 has a place of its own for all that is of blocks.)
    let blocks = if format == 3 { c.compound("Blocks") } else { Some(c) };
    let offset = whole(c.get("Offset")).unwrap_or_default();
    let meta = c.compound("Metadata");
    (b.name, b.author) = (text(meta, "Name"), text(meta, "Author"));
    // WorldEdit's version 2 says here where it stood in the world, and beside it how far that was
    // from who copied it.
    let away = ["WEOffsetX", "WEOffsetY", "WEOffsetZ"].map(|k| meta.and_then(|m| m.int(k)));
    b.offset = match away {
        [Some(x), Some(y), Some(z)] => [x as i32, y as i32, z as i32],
        _ => offset,
    };
    if let Some(blocks) = blocks {
        let palette = blocks.compound("Palette").ok_or("the file has no palette")?;
        let mut states: Vec<Result<u16, String>> = vec![Ok(NONE); palette.0.len()];
        for (name, i) in &palette.0 {
            let i = i.as_i64().unwrap_or(-1) as usize;
            if i >= 1 << 16 {
                return Err("the palette is broken".into());
            }
            if i >= states.len() {
                states.resize(i + 1, Ok(NONE));
            }
            let (name, props) = old::split(name);
            states[i] = block(name, &props, from);
        }
        let data = blocks.byte_array(if format == 3 { "Data" } else { "BlockData" }).ok_or("the file has no blocks")?;
        let mut bytes = data.iter();
        for i in 0..b.cells.len() {
            let (mut n, mut shift) = (0u32, 0);
            loop {
                let v = *bytes.next().ok_or("the file has fewer blocks than it says")?;
                n |= (v as u32 & 0x7f) << shift;
                shift += 7;
                if v & 0x80 == 0 {
                    break;
                }
                if shift > 28 {
                    return Err("a number in the file is broken".into());
                }
            }
            b.put(i, states.get(n as usize).ok_or("a block is not in the palette")?);
        }
        for t in blocks.list("BlockEntities").or_else(|| blocks.list("TileEntities")).unwrap_or(&[]) {
            let Some(t) = t.as_compound() else { continue };
            let Some(i) = whole(t.get("Pos")).and_then(|p| b.place(p)) else { continue };
            let data = if format == 3 { t.compound("Data").cloned().unwrap_or_default() } else { t.clone() };
            b.hold(i, data, from);
        }
    }
    let size = b.size.map(|s| s as f64);
    for e in c.list("Entities").unwrap_or(&[]) {
        let Some(e) = e.as_compound() else { continue };
        let Some(at) = three(e.get("Pos")) else { continue };
        // Version 2 has them where they were in the world, but not all programs do.
        let inside = |p: &[f64; 3]| (0..3).all(|a| p[a] > -1.0 && p[a] < size[a] + 1.0);
        let moved: [f64; 3] = std::array::from_fn(|a| at[a] - offset[a] as f64);
        let Some(at) = (if format == 3 { [at, moved] } else { [moved, at] }).into_iter().find(inside) else { continue };
        let mut data = if format == 3 { e.compound("Data").cloned().unwrap_or_default() } else { e.clone() };
        data.remove("Id");
        data.insert("id", Tag::String(e.str("Id").or_else(|| e.str("id")).unwrap_or("").into()));
        b.add(at, data, from);
    }
    Ok(b)
}

/// The numbers of `bits` bits in a row of longs, one after the other without a gap.
fn packed(longs: &[i64], bits: usize, i: usize) -> Option<usize> {
    let (word, shift) = (i * bits / 64, i * bits % 64);
    let mut v = *longs.get(word)? as u64 >> shift;
    if shift + bits > 64 {
        v |= (*longs.get(word + 1)? as u64) << (64 - shift);
    }
    Some((v & ((1u64 << bits) - 1)) as usize)
}

/// Litematica's (`.litematic`): several boxes, each with a palette of its own.
pub fn litematic(c: &Compound) -> Result<Building, String> {
    let from = version(c, "MinecraftDataVersion", FIRST_SPONGE);
    // (A box may go backwards from where it begins.)
    struct Region<'a> {
        start: [i32; 3],
        low: [i32; 3],
        size: [i32; 3],
        c: &'a Compound,
    }
    let xyz = |c: Option<&Compound>| ["x", "y", "z"].map(|k| c.and_then(|c| c.int(k)).unwrap_or(0) as i32);
    let mut regions = Vec::new();
    for (_, r) in &c.compound("Regions").expect("it was there").0 {
        let Some(r) = r.as_compound() else { continue };
        let (start, size) = (xyz(r.compound("Position")), xyz(r.compound("Size")));
        let low = std::array::from_fn(|a| if size[a] < 0 { start[a].saturating_add(size[a]).saturating_add(1) } else { start[a] });
        regions.push(Region { start, low, size: size.map(|s| s.saturating_abs()), c: r });
    }
    regions.retain(|r| r.size.iter().all(|&s| s > 0));
    let Some(first) = regions.first() else { return Err("there is nothing in it".into()) };
    let (mut lo, mut hi) = (first.low, first.low);
    for r in &regions {
        for a in 0..3 {
            lo[a] = lo[a].min(r.low[a]);
            hi[a] = hi[a].max(r.low[a].saturating_add(r.size[a]));
        }
    }
    let mut b = empty(std::array::from_fn(|a| hi[a].abs_diff(lo[a])))?;
    let meta = c.compound("Metadata");
    (b.name, b.author) = (text(meta, "Name"), text(meta, "Author"));
    b.offset = lo;
    for r in &regions {
        let at: [i32; 3] = std::array::from_fn(|a| r.low[a] - lo[a]);
        let states: Vec<Result<u16, String>> = r.c.list("BlockStatePalette").unwrap_or(&[]).iter().map(|t| listed(t, from)).collect();
        let bits = (usize::BITS - states.len().saturating_sub(1).leading_zeros()).max(2) as usize;
        let longs = r.c.long_array("BlockStates").unwrap_or(&[]);
        let mut i = 0;
        for y in 0..r.size[1] {
            for z in 0..r.size[2] {
                for x in 0..r.size[0] {
                    let state = packed(longs, bits, i).and_then(|n| states.get(n)).ok_or("the file has fewer blocks than it says")?;
                    i += 1;
                    let cell = b.place([at[0] + x, at[1] + y, at[2] + z]).expect("it is large enough");
                    // Where two boxes lie in one another, the air of one is not on top of the other.
                    if b.cells[cell] == NONE || *state != Ok(0) {
                        b.put(cell, state);
                    }
                }
            }
        }
        for t in r.c.list("TileEntities").unwrap_or(&[]) {
            let Some(t) = t.as_compound() else { continue };
            // (In some versions the data is a level further in.)
            let p = xyz(Some(t));
            let Some(cell) = b.place(std::array::from_fn(|a| at[a] + p[a])) else { continue };
            b.hold(cell, t.compound("TileNBT").unwrap_or(t).clone(), from);
        }
        for e in r.c.list("Entities").unwrap_or(&[]) {
            let Some(e) = e.as_compound() else { continue };
            let e = e.compound("EntityData").unwrap_or(e);
            let Some(p) = three(e.get("Pos")) else { continue };
            // From where the box begins, not from its lowest corner.
            b.add(std::array::from_fn(|a| p[a] + (r.start[a] - lo[a]) as f64), e.clone(), from);
        }
    }
    Ok(b)
}

/// The game's own templates (`.nbt`).
pub fn structure(c: &Compound) -> Result<Building, String> {
    let from = version(c, "DataVersion", 0);
    let size = whole(c.get("size")).ok_or("the file does not say its size")?;
    let mut b = empty(size.map(|v| v.max(0) as u32))?;
    let first = c.list("palettes").and_then(|p| p.first()).and_then(Tag::as_list);
    let palette = first.or_else(|| c.list("palette")).unwrap_or(&[]);
    let states: Vec<Result<u16, String>> = palette.iter().map(|t| listed(t, from)).collect();
    for t in c.list("blocks").unwrap_or(&[]) {
        let Some(t) = t.as_compound() else { continue };
        let Some(i) = whole(t.get("pos")).and_then(|p| b.place(p)) else { continue };
        let state = t.int("state").and_then(|n| states.get(n as usize)).ok_or("a block is not in the palette")?;
        b.put(i, state);
        if let Some(nbt) = t.compound("nbt") {
            b.hold(i, nbt.clone(), from);
        }
    }
    b.author = text(Some(c), "author");
    for e in c.list("entities").unwrap_or(&[]) {
        let Some(e) = e.as_compound() else { continue };
        if let (Some(at), Some(nbt)) = (three(e.get("pos")), e.compound("nbt")) {
            b.add(at, nbt.clone(), from);
        }
    }
    if from < old::NAMES {
        super::before::finish(&mut b);
    }
    Ok(b)
}
