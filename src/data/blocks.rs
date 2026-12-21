//! Block state and biome registries, decoded once from the embedded assets.
#![allow(dead_code)] // registry data used by later gameplay milestones

use std::collections::HashMap;
use std::sync::OnceLock;

static BLOCKS_BIN: &[u8] = include_bytes!("../../assets/blocks.bin");
static BLOCKINFO_BIN: &[u8] = include_bytes!("../../assets/blockinfo.bin");
static BIOMES_BIN: &[u8] = include_bytes!("../../assets/biomes.bin");

pub struct Property {
    pub name: &'static str,
    pub values: Vec<&'static str>,
}

pub struct BlockDef {
    /// Without the `minecraft:` prefix.
    pub name: &'static str,
    pub base: u16,
    pub default: u16,
    /// In state-id radix order (the last property varies fastest).
    pub props: Vec<Property>,
}

impl BlockDef {
    pub fn state_count(&self) -> u16 {
        self.props.iter().map(|p| p.values.len() as u16).product()
    }
}

pub mod flag {
    pub const AIR: u16 = 1;
    pub const SOLID: u16 = 1 << 1;
    pub const SKYLIGHT_DOWN: u16 = 1 << 2;
    pub const SOLID_RENDER: u16 = 1 << 3;
    pub const CAN_OCCLUDE: u16 = 1 << 4;
    pub const REPLACEABLE: u16 = 1 << 5;
    pub const BLOCK_ENTITY: u16 = 1 << 6;
    pub const RANDOM_TICKS: u16 = 1 << 7;
    pub const LIQUID: u16 = 1 << 8;
    pub const REQUIRES_TOOL: u16 = 1 << 9;
    pub const HAS_FLUID: u16 = 1 << 10;
    pub const SHAPE_OCCLUSION: u16 = 1 << 11;
    pub const CONDUCTOR: u16 = 1 << 12;
    pub const FLAMMABLE_LAVA: u16 = 1 << 13;
}

#[derive(Clone, Copy, Debug)]
pub struct StateInfo {
    pub emission: u8,
    pub dampening: u8,
    pub flags: u16,
    pub hardness: f32,
    pub shape: u16,
}

impl StateInfo {
    #[inline]
    pub fn has(&self, f: u16) -> bool {
        self.flags & f != 0
    }
}

pub struct Registry {
    pub blocks: Vec<BlockDef>,
    by_name: HashMap<&'static str, u16>,
    state_block: Vec<u16>,
    pub info: Vec<StateInfo>,
    pub shapes: Vec<Vec<[f32; 6]>>,
    pub biomes: Vec<(&'static str, i16)>,
    biome_by_name: HashMap<&'static str, u8>,
}

struct Rd {
    b: &'static [u8],
    i: usize,
}
impl Rd {
    fn u8(&mut self) -> u8 {
        self.i += 1;
        self.b[self.i - 1]
    }
    fn u16(&mut self) -> u16 {
        self.i += 2;
        u16::from_le_bytes([self.b[self.i - 2], self.b[self.i - 1]])
    }
    fn u32(&mut self) -> u32 {
        self.i += 4;
        u32::from_le_bytes(self.b[self.i - 4..self.i].try_into().unwrap())
    }
    fn f32(&mut self) -> f32 {
        f32::from_bits(self.u32())
    }
    fn s(&mut self) -> &'static str {
        let n = self.u8() as usize;
        self.i += n;
        std::str::from_utf8(&self.b[self.i - n..self.i]).unwrap()
    }
}

pub fn registry() -> &'static Registry {
    static R: OnceLock<Registry> = OnceLock::new();
    R.get_or_init(|| {
        let mut r = Rd { b: BLOCKS_BIN, i: 0 };
        let n = r.u16() as usize;
        let mut blocks = Vec::with_capacity(n);
        for _ in 0..n {
            let name = r.s();
            let base = r.u16();
            let default = r.u16();
            let np = r.u8();
            let mut props = Vec::with_capacity(np as usize);
            for _ in 0..np {
                let pname = r.s();
                let nv = r.u8();
                props.push(Property { name: pname, values: (0..nv).map(|_| r.s()).collect() });
            }
            blocks.push(BlockDef { name, base, default, props });
        }
        let mut r = Rd { b: BLOCKINFO_BIN, i: 0 };
        let ns = r.u32() as usize;
        let mut info = Vec::with_capacity(ns);
        for _ in 0..ns {
            info.push(StateInfo { emission: r.u8(), dampening: r.u8(), flags: r.u16(), hardness: r.f32(), shape: r.u16() });
        }
        let nsh = r.u32() as usize;
        let mut shapes = Vec::with_capacity(nsh);
        for _ in 0..nsh {
            let nb = r.u8();
            shapes.push((0..nb).map(|_| [r.f32(), r.f32(), r.f32(), r.f32(), r.f32(), r.f32()]).collect());
        }
        let mut state_block = vec![0u16; ns];
        let mut by_name = HashMap::with_capacity(n);
        for (bi, b) in blocks.iter().enumerate() {
            by_name.insert(b.name, bi as u16);
            for s in b.base..b.base + b.state_count() {
                state_block[s as usize] = bi as u16;
            }
        }
        let mut r = Rd { b: BIOMES_BIN, i: 0 };
        let nb = r.u16() as usize;
        let mut biomes = Vec::with_capacity(nb);
        let mut biome_by_name = HashMap::new();
        for i in 0..nb {
            let name = r.s();
            let bid = r.u16() as i16;
            biomes.push((name, bid));
            biome_by_name.insert(name, i as u8);
        }
        Registry { blocks, by_name, state_block, info, shapes, biomes, biome_by_name }
    })
}

fn strip(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

impl Registry {
    /// A block's id in vanilla's block registry, which is what the Java protocol means by a
    /// block (block events, the mined statistics). The registry is in state id order;
    /// `blocks` is in name order.
    pub fn network_id(&self, block: u16) -> u32 {
        static IDS: OnceLock<Vec<u16>> = OnceLock::new();
        let ids = IDS.get_or_init(|| {
            let mut order: Vec<u16> = (0..self.blocks.len() as u16).collect();
            order.sort_by_key(|&i| self.blocks[i as usize].base);
            let mut ids = vec![0; order.len()];
            for (rank, i) in order.into_iter().enumerate() {
                ids[i as usize] = rank as u16;
            }
            ids
        });
        ids.get(block as usize).copied().unwrap_or(0) as u32
    }

    #[inline]
    pub fn info(&self, state: u16) -> &StateInfo {
        &self.info[state as usize]
    }

    /// Index of the block a state belongs to (registry order of `blocks.bin`).
    #[inline]
    pub fn block_index(&self, state: u16) -> u16 {
        self.state_block[state as usize]
    }

    #[inline]
    pub fn block_of(&self, state: u16) -> &BlockDef {
        &self.blocks[self.state_block[state as usize] as usize]
    }

    pub fn block(&self, name: &str) -> Option<&BlockDef> {
        self.by_name.get(strip(name)).map(|&i| &self.blocks[i as usize])
    }

    /// Resolve a block name and (possibly partial) properties to a state id. Missing or
    /// unknown property values fall back to the block's default state values.
    pub fn state<'a>(&self, name: &str, props: impl Fn(&str) -> Option<&'a str>) -> Option<u16> {
        let b = self.block(name)?;
        let mut idx: u32 = 0;
        let default_idx = (b.default - b.base) as u32;
        let mut radix: u32 = b.state_count() as u32;
        for p in &b.props {
            radix /= p.values.len() as u32;
            let def_val = (default_idx / radix) % p.values.len() as u32;
            let v = props(p.name).and_then(|v| p.values.iter().position(|x| *x == v)).map(|i| i as u32).unwrap_or(def_val);
            idx += v * radix;
        }
        Some(b.base + idx as u16)
    }

    /// Property (name, value) pairs of a state.
    pub fn props(&self, state: u16) -> impl Iterator<Item = (&'static str, &'static str)> + '_ {
        let b = self.block_of(state);
        let mut rem = (state - b.base) as u32;
        let mut radix: u32 = b.state_count() as u32;
        b.props.iter().map(move |p| {
            radix /= p.values.len() as u32;
            let v = rem / radix;
            rem %= radix;
            (p.name, p.values[v as usize])
        })
    }

    pub fn prop(&self, state: u16, name: &str) -> Option<&'static str> {
        self.props(state).find(|(k, _)| *k == name).map(|(_, v)| v)
    }

    /// Same block with one property changed.
    pub fn with_prop(&self, state: u16, name: &str, value: &str) -> u16 {
        let b = self.block_of(state);
        let cur: Vec<(&str, &str)> = self.props(state).collect();
        self.state(b.name, |k| if k == name { Some(value) } else { cur.iter().find(|(n, _)| *n == k).map(|(_, v)| *v) }).unwrap_or(state)
    }

    pub fn biome(&self, name: &str) -> Option<u8> {
        self.biome_by_name.get(strip(name)).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::generated as ids;

    #[test]
    fn names_and_props_roundtrip() {
        let r = registry();
        assert_eq!(r.state("minecraft:stone", |_| None), Some(ids::STONE));
        assert_eq!(r.state("grass_block", |_| None), Some(ids::GRASS_BLOCK));
        for s in 0..ids::JAVA_STATE_COUNT as u16 {
            let b = r.block_of(s);
            let props: Vec<_> = r.props(s).collect();
            let back = r.state(b.name, |k| props.iter().find(|(n, _)| *n == k).map(|(_, v)| *v));
            assert_eq!(back, Some(s), "{} {:?}", b.name, props);
        }
        assert!(r.info(ids::AIR).has(flag::AIR));
        assert_eq!(r.info(ids::STONE).dampening, 15);
        let torch = r.state("torch", |_| None).unwrap();
        assert_eq!(r.info(torch).emission, 14);
        assert_eq!(r.biomes[r.biome("plains").unwrap() as usize].1, 1);
    }
}
