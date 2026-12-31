//! Buildings in the files of other programs, for plugins (plugin API 0.94). None of it needs the
//! world, so jobs may do it as well.

use super::{BlockArea, Building, BuildingEntity, BuildingFormat};
use crate::command::snbt::{parse_str, to_snbt};
use crate::nbt::{Compound, Tag};
use crate::world::building::{self, Format, NONE};
use std::collections::BTreeMap;

pub fn read(file: &[u8]) -> Result<Building, String> {
    building::read(file).map(|(b, _)| told(b))
}

pub fn write(b: &Building, format: BuildingFormat) -> Result<Vec<u8>, String> {
    let format = match format {
        BuildingFormat::Structure => Format::Structure,
        BuildingFormat::Schematic => Format::Schematic,
        BuildingFormat::Litematic => Format::Litematic,
        BuildingFormat::Bedrock => Format::Bedrock,
    };
    Ok(building::write(&understood(b)?, format))
}

/// A template of the server's.
pub fn of_template(id: &str) -> Result<Building, String> {
    let t = crate::world::worldgen::structure::template::find(&super::own_names::template(id)).ok_or_else(|| format!("there is no template {}", crate::data::start_files::full(id)))?;
    building::Building::from_template(&t).map(told)
}

/// As plugins see one.
pub fn told(b: building::Building) -> Building {
    let mut palette: Vec<String> = Vec::new();
    let mut number: rustc_hash::FxHashMap<u16, u16> = Default::default();
    let mut blocks = Vec::with_capacity(b.cells.len());
    // (Mostly the same as the one before.)
    let mut last = (NONE, u16::MAX);
    for &state in &b.cells {
        if last.0 != state || last.1 == u16::MAX {
            last = (
                state,
                *number.entry(state).or_insert_with(|| {
                    palette.push(if state == NONE { String::new() } else { crate::game::state_string(state) });
                    palette.len() as u16 - 1
                }),
            );
        }
        blocks.push(last.1);
    }
    let data = b.data.into_iter().map(|(at, c)| (at, to_snbt(&Tag::Compound(c)))).collect();
    let entities = b.entities.into_iter().map(|([x, y, z], c)| BuildingEntity { x, y, z, data: to_snbt(&Tag::Compound(c)) }).collect();
    let [width, height, depth] = b.size;
    Building {
        area: BlockArea { width, height, depth, palette, blocks, data },
        entities,
        offset: b.offset.into(),
        name: b.name,
        author: b.author,
        unknown: b.unknown.into_iter().collect(),
    }
}

/// The other way.
pub fn understood(b: &Building) -> Result<building::Building, String> {
    let a = &b.area;
    let count = [a.width, a.height, a.depth].iter().fold(1u64, |n, &s| n.saturating_mul(s as u64));
    if count > building::MOST {
        return Err(format!("{count} blocks are too many: at most {}", building::MOST));
    }
    if count != a.blocks.len() as u64 {
        return Err(format!("{} blocks are not {} x {} x {}", a.blocks.len(), a.width, a.height, a.depth));
    }
    let mut named: Vec<(usize, Compound)> = Vec::new();
    let mut palette = Vec::with_capacity(a.palette.len());
    for (i, name) in a.palette.iter().enumerate() {
        palette.push(if name.is_empty() {
            NONE
        } else {
            let block = crate::game::block_input(name)?;
            // (`chest{Items:[...]}`.)
            named.extend(block.nbt.map(|c| (i, c)));
            block.state
        });
    }
    let state = |n: &u16| palette.get(*n as usize).copied().ok_or_else(|| format!("there is no block {n} in a palette of {}", palette.len()));
    let cells = a.blocks.iter().map(state).collect::<Result<Vec<u16>, String>>()?;
    let mut data = BTreeMap::new();
    if !named.is_empty() {
        for (at, n) in a.blocks.iter().enumerate() {
            if let Some((_, c)) = named.iter().find(|(i, _)| *i == *n as usize) {
                data.insert(at as u32, c.clone());
            }
        }
    }
    for (at, c) in &a.data {
        if *at as usize >= cells.len() {
            return Err(format!("there is no place {at} among {} blocks", cells.len()));
        }
        data.insert(*at, compound(c)?);
    }
    let mut out = building::Building {
        size: [a.width, a.height, a.depth],
        cells,
        entities: living(&b.entities)?,
        offset: b.offset.into(),
        name: b.name.clone(),
        author: b.author.clone(),
        ..Default::default()
    };
    data.into_iter().for_each(|(at, c)| out.set_data(at as usize, c));
    Ok(out)
}

fn living(list: &[BuildingEntity]) -> Result<Vec<([f64; 3], Compound)>, String> {
    let mut out = Vec::with_capacity(list.len());
    for e in list {
        let c = compound(&e.data)?;
        if c.str("id").is_none() {
            return Err("something that lives in it has no id".into());
        }
        if ![e.x, e.y, e.z].iter().all(|v| v.is_finite()) {
            return Err("not a position".into());
        }
        out.push(([e.x, e.y, e.z], c));
    }
    Ok(out)
}

/// Only what lives in a building, as a template that has no blocks.
pub fn only_living(b: &Building) -> Result<crate::world::worldgen::structure::template::Template, String> {
    let some = building::Building { size: [b.area.width, b.area.height, b.area.depth], entities: living(&b.entities)?, ..Default::default() };
    Ok(some.template())
}

fn compound(s: &str) -> Result<Compound, String> {
    match parse_str(s.trim()) {
        Ok(Tag::Compound(c)) => Ok(c),
        Ok(_) => Err(format!("\"{}\" is no compound", s.chars().take(40).collect::<String>())),
        Err(e) => Err(format!("bad data: {}", e.msg().to_plain())),
    }
}
