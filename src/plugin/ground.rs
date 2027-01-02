//! Land that plugins make themselves (`make-chunk`): what they say, as the generator takes it.
//!
//! The generator's threads ask for it, several at once (`world::worldgen::own`); each is given an
//! instance of the plugin of its own (`LandMaker` in the runtime).

use super::MadeChunk;
use crate::command::args::{Arg, BlockInput, ParseCtx, parse};
use crate::command::reader::Reader;
use crate::command::snbt::parse_compound;
use crate::command::tree::Parser;
use crate::world::worldgen::own::{Land, find};
use std::time::Duration;

/// How long a plugin may take to make one chunk.
pub const TIME: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });
/// An instance that has made no chunk for this long goes.
pub const IDLE: Duration = Duration::from_secs(30);

fn block(name: &str) -> Result<BlockInput, String> {
    match parse(&Parser::BlockState, &mut Reader::new(name), &ParseCtx::new(4)) {
        Ok(Arg::Block(b)) => Ok(b),
        _ => Err(super::near::block(name)),
    }
}

/// A chunk a plugin made, with the game's own block states.
pub fn land(made: MadeChunk) -> Result<Land, String> {
    let palette = made.palette.iter().map(|b| block(b)).collect::<Result<Vec<_>, _>>()?;
    let mut contents = Vec::with_capacity(made.contents.len());
    for (at, data) in &made.contents {
        let data = parse_compound(&mut Reader::new(data.trim())).map_err(|e| format!("what is in block {at} cannot be read: {}", e.msg().to_plain()))?;
        contents.push((*at, data));
    }
    // (What `contents` says about a block counts more than what its name says.)
    let filled: Vec<u16> = (0..=u16::MAX).zip(&palette).filter(|(_, b)| b.nbt.is_some()).map(|(i, _)| i).collect();
    if !filled.is_empty() {
        let named: std::collections::HashSet<u32> = contents.iter().map(|(at, _)| *at).collect();
        let data = |b: u16| palette.get(b as usize)?.nbt.as_ref();
        find(&made.blocks, &filled, |b| data(b).is_some(), |at, b| {
            if let Some(data) = data(b).filter(|_| !named.contains(&at)) {
                contents.push((at, data.clone()));
            }
        });
    }
    let states: Vec<u16> = palette.iter().map(|b| b.state).collect();
    let mut blocks = made.blocks;
    if let Err(b) = named(&mut blocks, &states) {
        return Err(format!("there is no block {b} in its palette of {}", palette.len()));
    }
    Ok(Land { blocks, states, contents, biomes: made.biomes, dressed: made.dressed })
}

/// Put the block states in the place of the numbers of a palette. There are 98,304 of them in a chunk,
/// and mostly 16 beside each other are the same. An error: the first that is none of the palette's.
fn named(blocks: &mut [u16], states: &[u16]) -> Result<(), u16> {
    let state = |b: u16| states.get(b as usize).copied().ok_or(b);
    let (rows, rest) = blocks.as_chunks_mut::<16>();
    // The row before, and what it was made of.
    let mut last = None;
    for row in rows {
        let one = row[0];
        if *row == [one; 16] {
            let is = match last {
                Some((b, is)) if b == one => is,
                _ => state(one)?,
            };
            last = Some((one, is));
            *row = [is; 16];
        } else {
            for b in row {
                *b = state(*b)?;
            }
        }
    }
    for b in rest {
        *b = state(*b)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nbt::Tag;

    fn made(palette: &[&str], blocks: &[u16], contents: &[(u32, &str)]) -> MadeChunk {
        MadeChunk {
            palette: palette.iter().map(|b| b.to_string()).collect(),
            blocks: blocks.to_vec(),
            contents: contents.iter().map(|(at, c)| (*at, c.to_string())).collect(),
            biomes: Vec::new(),
            dressed: true,
        }
    }

    #[test]
    fn a_plugins_chunk_becomes_land() {
        let state = |b: &str| block(b).unwrap().state;
        let chest = "chest[facing=west]{LootTable:\"minecraft:chests/simple_dungeon\"}";
        let l = land(made(&["air", "minecraft:oak_log[axis=x]", chest], &[1, 0, 2, 2], &[(3, "{Items:[]}")])).unwrap();
        assert_eq!(l.blocks, [state("oak_log[axis=x]"), 0, state("chest[facing=west]"), state("chest[facing=west]")]);
        assert!(l.dressed && l.biomes.is_empty());
        // The chest with a loot table by its name, and the one that has something else in it.
        let mut contents = l.contents;
        contents.sort_by_key(|(at, _)| *at);
        assert_eq!(contents.iter().map(|(at, _)| *at).collect::<Vec<_>>(), [2, 3]);
        assert!(matches!(contents[0].1.get("LootTable"), Some(Tag::String(s)) if &**s == "minecraft:chests/simple_dungeon"));
        assert!(contents[1].1.get("Items").is_some() && contents[1].1.get("LootTable").is_none());
    }

    #[test]
    fn mistakes_in_a_plugins_chunk_are_told() {
        assert_eq!(land(made(&["mud_brick"], &[0], &[])), Err("unknown block mud_brick: did you mean minecraft:mud_bricks?".into()));
        assert_eq!(land(made(&["stone"], &[0, 1], &[])), Err("there is no block 1 in its palette of 1".into()));
        let torn = land(made(&["chest"], &[0], &[(0, "{Items")])).unwrap_err();
        assert!(torn.starts_with("what is in block 0 cannot be read"), "{torn}");
    }
}
