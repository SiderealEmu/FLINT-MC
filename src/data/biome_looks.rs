//! Looks that biomes can take on for a time: plains in winter, a wood in autumn. A look is a
//! biome's file with some of it changed (`worldgen/biome_look/<name>.json` in a data pack or
//! among a plugin's files: `{"of": "minecraft:plains", "changes": {..}}`, the changes being a
//! JSON merge patch). No land is ever made of one and none is saved: while a biome wears a look
//! (`wear`), players are shown the look in its place, and the weather goes by the look's
//! climate. The biome keeps its name, its mobs and what grows in it.
//!
//! Both editions hear of all looks as they join, as biomes that come after the real ones.

use super::blocks::{FIRST_BEDROCK_PACK_BIOME, MAX_BIOMES, registry};
use super::start_files;
use crate::world::worldgen::biome::BiomeData;
use serde_json::Value;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU16, AtomicU32, Ordering};

pub const FOLDER: &str = "worldgen/biome_look";
/// Bedrock's numbers for biomes end not far above.
const MOST: usize = 2_000;

/// A look as the packs have it.
pub struct File {
    /// `seasons:winter/plains`.
    pub id: String,
    /// The biome it is for, without `minecraft:`.
    pub of: String,
    /// That biome's file with the changes.
    pub json: Value,
}

/// All looks, in the order clients number them. (Asks nothing of the block registry, which may
/// not be there yet.)
pub fn files() -> &'static [File] {
    static F: OnceLock<Vec<File>> = OnceLock::new();
    F.get_or_init(|| {
        let mut out: Vec<File> = start_files::entries(FOLDER).filter_map(|(id, v)| read(start_files::full(id), &v)).collect();
        out.sort_by(|a, b| start_files::id_order(&a.id, &b.id));
        if out.len() > MOST {
            log::warn!("there are {} looks for biomes: only the first {MOST} are used", out.len());
            out.truncate(MOST);
        }
        out
    })
}

fn read(id: String, v: &Value) -> Option<File> {
    let (Some(of), Some(changes)) = (v.get("of").and_then(Value::as_str), v.get("changes").filter(|c| c.is_object())) else {
        log::warn!("the look {id} is left out: it needs `of`, a biome, and `changes`, an object");
        return None;
    };
    let of = of.strip_prefix("minecraft:").unwrap_or(of);
    // (A look for a biome of a plugin that is not here is no mistake.)
    let mut json = super::items::datapack_json(&format!("worldgen/biome/{of}"))?;
    crate::game::plugin_packs::merge(&mut json, changes);
    // What lives and grows there is the biome's.
    if let Some(o) = json.as_object_mut() {
        for k in ["features", "carvers", "spawners", "spawn_costs"] {
            o.remove(k);
        }
    }
    let mut shown = json.clone();
    if let Some(o) = shown.as_object_mut() {
        o.insert("carvers".into(), Value::Array(Vec::new()));
        o.insert("features".into(), Value::Array(Vec::new()));
    }
    // A client that cannot read one entry of a registry does not get in at all.
    if let Some(format) = crate::game::entry_format::of("worldgen/biome")
        && let Err(e) = crate::game::codec::of_json(|| crate::game::codec::read(format, &crate::game::predicate::json_tag(&shown))).result()
    {
        log::warn!("the look {id} is left out: {e}");
        return None;
    }
    Some(File { id, of: of.to_string(), json })
}

/// A look of a biome that this world has.
pub struct Look {
    pub file: &'static File,
    /// The biome it is for.
    pub of: u8,
    climate: BiomeData,
}

/// What can be worn, by its place in `files`.
fn looks() -> &'static [Option<Look>] {
    static L: OnceLock<Vec<Option<Look>>> = OnceLock::new();
    L.get_or_init(|| files().iter().map(|file| Some(Look { file, of: registry().biome(&file.of)?, climate: BiomeData::climate_of(&file.json) })).collect())
}

/// All that can be worn.
pub fn all() -> impl Iterator<Item = &'static Look> {
    looks().iter().flatten()
}

pub fn bedrock_id(place: usize) -> i16 {
    FIRST_BEDROCK_PACK_BIOME + (MAX_BIOMES + place) as i16
}

/// What each biome wears: 0 nothing, else the look's place and one.
static WORN: [AtomicU16; MAX_BIOMES] = [const { AtomicU16::new(0) }; MAX_BIOMES];
/// How often that has changed.
static CHANGES: AtomicU32 = AtomicU32::new(0);

/// How often a biome has changed its look (0: none has ever worn one).
pub fn changes() -> u32 {
    CHANGES.load(Ordering::Acquire)
}

fn worn_at(biome: u8) -> Option<usize> {
    if changes() == 0 {
        return None;
    }
    (WORN[biome as usize].load(Ordering::Acquire) as usize).checked_sub(1)
}

/// The look a biome wears.
pub fn worn(biome: u8) -> Option<&'static Look> {
    looks().get(worn_at(biome)?)?.as_ref()
}

/// The look that `find` gave this number (0: none).
pub fn dressed_in(look: u16) -> Option<&'static Look> {
    looks().get((look as usize).checked_sub(1)?)?.as_ref()
}

/// The climate the look brings, while the biome wears one.
pub fn climate(biome: u8) -> Option<&'static BiomeData> {
    worn(biome).map(|l| &l.climate)
}

/// The number Java clients know what is shown of a biome by.
pub fn java_number(biome: u16) -> u32 {
    worn_at(biome as u8).map_or(biome as u32, |i| (registry().biomes.len() + i) as u32)
}

/// How many biomes Java clients know of.
pub fn java_count() -> usize {
    registry().biomes.len() + files().len()
}

/// The number Bedrock clients know what is shown of a biome by (below 0: they have none).
pub fn bedrock_number(biome: u16) -> i16 {
    worn_at(biome as u8).map_or_else(|| registry().biomes[biome as usize].1, bedrock_id)
}

/// The biomes and what each is to wear (none: nothing), by their names. Nothing is done if one of
/// them is wrong.
pub fn find(wanted: &[(String, Option<String>)]) -> Result<Vec<(u8, u16)>, String> {
    let find = |(biome, look): &(String, Option<String>)| {
        let b = registry().biome(biome).ok_or_else(|| format!("there is no biome {biome}"))?;
        let Some(look) = look else { return Ok((b, 0)) };
        let id = start_files::full(look);
        let at = looks().iter().position(|l| l.as_ref().is_some_and(|l| l.file.id == id)).ok_or_else(|| format!("there is no look {id}"))?;
        if looks()[at].as_ref().is_some_and(|l| l.of != b) {
            return Err(format!("the look {id} is not for {biome}"));
        }
        Ok((b, at as u16 + 1))
    };
    wanted.iter().map(find).collect()
}

/// Let biomes wear what `find` gave, between two ticks (`Sim::tick_repaint`). Which of them look
/// different now.
pub fn wear(what: &[(u8, u16)]) -> Vec<u8> {
    let changed: Vec<u8> = what.iter().filter(|(b, look)| WORN[*b as usize].swap(*look, Ordering::AcqRel) != *look).map(|(b, _)| *b).collect();
    if !changed.is_empty() {
        CHANGES.fetch_add(1, Ordering::AcqRel);
    }
    changed
}
