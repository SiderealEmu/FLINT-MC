//! Block sound sets (`BlockSoundSet`, data-driven since 26.x): which set each block state uses
//! comes from the vanilla code (tools/extractor/SoundDump.java -> assets/block_sounds.bin); the
//! sets themselves (volume, pitch, sound events) from the data pack's `block_sound_set` folder.

use super::reloaded::Reloaded;
use std::sync::OnceLock;

static RAW: &[u8] = include_bytes!("../../assets/block_sounds.bin");

/// One block sound set. Sound events are Java names without `minecraft:`, "" when absent.
#[derive(Debug, Default)]
#[allow(dead_code)] // break, place, hit and fall sounds: for block sounds next
pub struct BlockSounds {
    pub name: &'static str,
    pub volume: f32,
    pub pitch: f32,
    pub break_sound: &'static str,
    pub step: &'static str,
    pub place: &'static str,
    pub hit: &'static str,
    pub fall: &'static str,
}

impl BlockSounds {
    /// `#sounds_wooden`: hooves sound of wood on it.
    pub fn wooden(&self) -> bool {
        static SETS: Reloaded<Vec<String>> = Reloaded::new();
        SETS.get_or_init(|| super::start_files::tag_ids("block_sound_set", "sounds_wooden").unwrap_or_default()).iter().any(|s| s == self.name)
    }
}

struct Table {
    sets: Vec<BlockSounds>,
    /// Set index per block state (Java state id), 255 for none.
    states: Vec<u8>,
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let leak = |v: &serde_json::Value| -> &'static str {
            // A sound event is a registry name or an inline {"sound_id": .., "range": ..}.
            let s = v.as_str().or_else(|| v["sound_id"].as_str()).unwrap_or("");
            let s = s.strip_prefix("minecraft:").unwrap_or(s);
            if s.is_empty() { "" } else { Box::leak(s.to_string().into_boxed_str()) }
        };
        let mut i = 1;
        let mut sets = Vec::with_capacity(RAW[0] as usize);
        for _ in 0..RAW[0] {
            let len = RAW[i] as usize;
            let name: &'static str = std::str::from_utf8(&RAW[i + 1..i + 1 + len]).unwrap();
            i += len + 2; // (a byte after the name says whether it was wooden)
            let j = super::items::datapack_json(&format!("block_sound_set/{name}")).unwrap_or_default();
            sets.push(BlockSounds {
                name,
                volume: j["volume"].as_f64().unwrap_or(1.0) as f32,
                pitch: j["pitch"].as_f64().unwrap_or(1.0) as f32,
                break_sound: leak(&j["break_sound"]),
                step: leak(&j["step_sound"]),
                place: leak(&j["place_sound"]),
                hit: leak(&j["hit_sound"]),
                fall: leak(&j["fall_sound"]),
            });
        }
        let mut states = Vec::with_capacity(40000);
        for run in RAW[i..].chunks_exact(3) {
            let n = u16::from_le_bytes([run[0], run[1]]) as usize;
            states.extend(std::iter::repeat_n(run[2], n));
        }
        // Blocks plugins add sound like their templates.
        super::blocks::registry().extend_states(&mut states);
        Table { sets, states }
    })
}

/// `BlockState.getSounds(level)`; None for a state without a set (vanilla's empty set).
pub fn block_sounds(state: u16) -> Option<&'static BlockSounds> {
    let t = table();
    t.sets.get(*t.states.get(state as usize)? as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_sound_sets() {
        let reg = super::super::blocks::registry();
        let st = |n: &str| reg.block(n).unwrap().default;
        assert_eq!(table().states.len(), crate::data::java_to_bedrock().len());
        let grass = block_sounds(st("grass_block")).unwrap();
        assert_eq!((grass.name, grass.step, grass.volume, grass.pitch), ("grass", "block.grass.step", 1.0, 1.0));
        let anvil = block_sounds(st("anvil")).unwrap();
        assert_eq!((anvil.step, anvil.volume), ("block.anvil.step", 0.3));
        assert!(block_sounds(st("oak_planks")).unwrap().wooden());
        assert!(!block_sounds(st("stone")).unwrap().wooden());
        assert_eq!(block_sounds(st("white_wool")).unwrap().step, "block.wool.step");
    }
}
