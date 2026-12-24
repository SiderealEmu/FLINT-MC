//! Buildings for other programs.

use super::{Building, Format, NONE, bedrock};
use crate::data::blocks::registry;
use crate::data::generated::DATA_VERSION;
use crate::nbt::{Compound, Tag, write_root};
use std::collections::HashMap;

fn text(s: &str) -> Tag {
    Tag::String(s.into())
}

fn compound<const N: usize>(fields: [(&str, Tag); N]) -> Tag {
    Tag::Compound(Compound::of(fields.into_iter().map(|(k, v)| (k.to_string(), v)).collect()))
}

fn list(l: Vec<Tag>) -> Tag {
    Tag::List(l.first().map_or(0, Tag::id), l)
}

fn doubles(v: [f64; 3]) -> Tag {
    list(v.map(Tag::Double).to_vec())
}

fn zipped(root: Compound) -> Vec<u8> {
    let mut raw = Vec::new();
    write_root(&root, &mut raw);
    let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut out, &raw).expect("memory takes it");
    out.finish().expect("memory takes it")
}

/// The file of a building in a format.
pub fn write(b: &Building, format: Format) -> Vec<u8> {
    match format {
        Format::Structure => zipped(b.template().save()),
        Format::Schematic => schematic(b),
        Format::Litematic => litematic(b),
        Format::Bedrock => bedrock::write(b),
    }
}

/// The states of a building, each once, and the place of every block's in them. No block is a
/// structure void: the programs leave alone what stands there.
fn palette(b: &Building) -> (Vec<u16>, Vec<u32>) {
    let void = registry().block("structure_void").map_or(0, |b| b.default);
    let (mut states, mut known) = (Vec::new(), HashMap::new());
    let mut number = |s: u16| {
        *known.entry(s).or_insert_with(|| {
            states.push(if s == NONE { void } else { s });
            states.len() as u32 - 1
        })
    };
    let cells = b.cells.iter().map(|&s| number(s)).collect();
    (states, cells)
}

/// Without the id that is said beside it.
fn data_of(c: &Compound) -> (String, Compound) {
    let mut c = c.clone();
    let id = c.remove("id").and_then(|t| t.as_str().map(str::to_string)).unwrap_or_default();
    (id, c)
}

/// Sponge's schematic, version 3, as WorldEdit writes it.
fn schematic(b: &Building) -> Vec<u8> {
    let (states, cells) = palette(b);
    let mut data = Vec::with_capacity(cells.len());
    for mut n in cells {
        while n >= 0x80 {
            data.push(n as u8 | 0x80);
            n >>= 7;
        }
        data.push(n as u8);
    }
    let named = |s: u16| {
        let r = registry();
        let props: Vec<String> = r.props(s).map(|(k, v)| format!("{k}={v}")).collect();
        let id = r.block_of(s).id().into_owned();
        if props.is_empty() { id } else { format!("{id}[{}]", props.join(",")) }
    };
    let held = b.data.iter().map(|(&i, c)| {
        let (id, c) = data_of(c);
        compound([("Pos", Tag::IntArray(b.position(i as usize).to_vec())), ("Id", Tag::String(id)), ("Data", Tag::Compound(c))])
    });
    let living = b.entities.iter().map(|(at, c)| {
        let (id, c) = data_of(c);
        compound([("Pos", doubles(*at)), ("Id", Tag::String(id)), ("Data", Tag::Compound(c))])
    });
    let mut meta = Compound::new();
    for (k, v) in [("Name", &b.name), ("Author", &b.author)] {
        if !v.is_empty() {
            meta.insert(k, text(v));
        }
    }
    let [w, h, d] = b.size.map(|v| Tag::Short(v as u16 as i16));
    let mut root = Compound::new();
    root.insert(
        "Schematic",
        compound([
            ("Version", Tag::Int(3)),
            ("DataVersion", Tag::Int(DATA_VERSION)),
            ("Metadata", Tag::Compound(meta)),
            ("Width", w),
            ("Height", h),
            ("Length", d),
            ("Offset", Tag::IntArray(b.offset.to_vec())),
            (
                "Blocks",
                compound([
                    ("Palette", Tag::Compound(Compound::of(states.iter().enumerate().map(|(i, &s)| (named(s), Tag::Int(i as i32))).collect()))),
                    ("Data", Tag::ByteArray(data)),
                    ("BlockEntities", list(held.collect())),
                ]),
            ),
            ("Entities", list(living.collect())),
        ]),
    );
    zipped(root)
}

/// Litematica's schematic, of one box.
fn litematic(b: &Building) -> Vec<u8> {
    let (mut states, mut cells) = palette(b);
    // Its first block is always air.
    let air = registry().block("air").map_or(0, |b| b.default);
    match states.iter().position(|&s| s == air) {
        Some(0) => {}
        Some(at) => {
            states.swap(0, at);
            let at = at as u32;
            cells.iter_mut().for_each(|n| {
                *n = if *n == 0 {
                    at
                } else if *n == at {
                    0
                } else {
                    *n
                }
            });
        }
        None => {
            states.insert(0, air);
            cells.iter_mut().for_each(|n| *n += 1);
        }
    }
    let bits = (usize::BITS - (states.len() - 1).leading_zeros()).max(2) as usize;
    let mut longs = vec![0u64; (cells.len() * bits).div_ceil(64)];
    for (i, &n) in cells.iter().enumerate() {
        let (word, shift) = (i * bits / 64, i * bits % 64);
        longs[word] |= (n as u64) << shift;
        if shift + bits > 64 {
            longs[word + 1] |= n as u64 >> (64 - shift);
        }
    }
    let xyz = |v: [i32; 3]| compound([("x", Tag::Int(v[0])), ("y", Tag::Int(v[1])), ("z", Tag::Int(v[2]))]);
    let one = |&s: &u16| {
        let mut c = Compound::new();
        c.insert("Name", Tag::String(registry().block_of(s).id().into_owned()));
        let props: Vec<(String, Tag)> = registry().props(s).map(|(k, v)| (k.to_string(), text(v))).collect();
        if !props.is_empty() {
            c.insert("Properties", Tag::Compound(Compound::of(props)));
        }
        Tag::Compound(c)
    };
    let held = b.data.iter().map(|(&i, c)| {
        let mut c = c.clone();
        ["x", "y", "z"].into_iter().zip(b.position(i as usize)).for_each(|(k, v)| c.insert(k, Tag::Int(v)));
        Tag::Compound(c)
    });
    let living = b.entities.iter().map(|(at, c)| {
        let mut c = c.clone();
        c.insert("Pos", doubles(*at));
        Tag::Compound(c)
    });
    let size = b.size.map(|v| v as i32);
    let blocks = b.cells.iter().filter(|&&s| s != NONE && s != air).count();
    let name = if b.name.is_empty() { "Building" } else { &b.name };
    let region = compound([
        ("Position", xyz([0; 3])),
        ("Size", xyz(size)),
        ("BlockStatePalette", list(states.iter().map(one).collect())),
        ("BlockStates", Tag::LongArray(longs.into_iter().map(|n| n as i64).collect())),
        ("TileEntities", list(held.collect())),
        ("Entities", list(living.collect())),
        ("PendingBlockTicks", list(Vec::new())),
        ("PendingFluidTicks", list(Vec::new())),
    ]);
    let mut root = Compound::new();
    root.insert("MinecraftDataVersion", Tag::Int(DATA_VERSION));
    root.insert("Version", Tag::Int(7));
    root.insert("SubVersion", Tag::Int(1));
    root.insert(
        "Metadata",
        compound([
            ("Name", text(name)),
            ("Author", text(&b.author)),
            ("Description", text("")),
            ("RegionCount", Tag::Int(1)),
            ("TotalBlocks", Tag::Int(blocks as i32)),
            ("TotalVolume", Tag::Int(b.cells.len() as i32)),
            ("EnclosingSize", xyz(size)),
            ("TimeCreated", Tag::Long(0)),
            ("TimeModified", Tag::Long(0)),
        ]),
    );
    root.insert("Regions", Tag::Compound(Compound::of(vec![(name.to_string(), region)])));
    zipped(root)
}
