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

    /// The block's full id: `minecraft:stone`, or a plugin block's own `gems:ruby_block`.
    pub fn id(&self) -> std::borrow::Cow<'static, str> {
        if self.name.contains(':') { self.name.into() } else { format!("minecraft:{}", self.name).into() }
    }
}

/// A block a plugin adds (`plugin::content`). It is a block of its own in every table:
/// its rows start as copies of a vanilla block's, its template, and then take the facts
/// given here. It comes after every vanilla block, and its states (one, or one for each
/// way it can be turned) after every vanilla state.
#[derive(Clone, Debug)]
pub struct Custom {
    /// The full id with its namespace: `gems:ruby_block`.
    pub name: &'static str,
    /// The vanilla block it starts as a copy of: one without properties, such as `stone`.
    pub template: &'static str,
    /// Its own hardness (the template's when None).
    pub hardness: Option<f32>,
    /// How well it stands up to explosions (the template's when None).
    pub blast_resistance: Option<f32>,
    /// The light it gives off, 0 to 15 (the template's when None).
    pub emission: Option<u8>,
    /// The tool that mines it fast: `pickaxe`, `axe`, `shovel` or `hoe` (None: no tool
    /// helps). It is in that tool's `mineable/` tag and in none of its template's tags.
    pub tool: Option<&'static str>,
    /// The least tool material that mines it: 0 any, 1 stone, 2 iron, 3 diamond.
    pub tier: u8,
    /// It drops nothing unless mined with a fitting tool.
    pub requires_tool: bool,
    /// Its loot table, a data-pack path like vanilla's `blocks/stone` ("" drops nothing).
    pub loot: &'static str,
    /// Whether it can be turned, and so which property its states have.
    pub turn: Turn,
    /// Whether it is a solid cube to look at, or lets sight and light through.
    pub look: Look,
}

/// How a plugin block is drawn, and with that whether light goes through it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    /// A cube nothing shows through, dark inside.
    #[default]
    Solid,
    /// A cube with holes in its pictures: what is behind and inside it shows.
    SeeThrough,
    /// Nothing is drawn where it stands (a plugin's model stands there instead).
    Unseen,
}

impl Look {
    /// Light and sight go through the block. To the game it is then a full cube like
    /// glass (its form is `WINDOW`), though it takes one level from the light as leaves
    /// do: a Java client is shown a leaf block and works the light out itself.
    pub fn open(self) -> bool {
        self != Look::Solid
    }
}

/// The vanilla block whose form (what light, support, mobs and suffocation make of it) a
/// plugin block has when light goes through it.
const WINDOW: &str = "glass";

/// How a plugin block can stand. A turned block has one state for each way, under the
/// property vanilla's blocks of that kind have, with vanilla's values in vanilla's order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Turn {
    /// One state: it always stands the same way.
    #[default]
    Fixed,
    /// Like a log: `axis` x, y or z.
    Axis,
    /// Like a furnace: `facing` north, south, west or east.
    Horizontal,
    /// Like a dispenser: `facing` any of the six ways.
    Facing,
}

impl Turn {
    /// The property, its values, and the value a block has by default.
    pub fn property(self) -> Option<(&'static str, &'static [&'static str], usize)> {
        match self {
            Turn::Fixed => None,
            Turn::Axis => Some(("axis", &["x", "y", "z"], 1)),
            Turn::Horizontal => Some(("facing", &["north", "south", "west", "east"], 0)),
            Turn::Facing => Some(("facing", &["north", "east", "south", "west", "up", "down"], 0)),
        }
    }

    /// How many states a block turned so has.
    pub fn states(self) -> usize {
        self.property().map_or(1, |(_, values, _)| values.len())
    }
}

/// The most states plugins' blocks can have (state ids are 16 bits and vanilla uses 37,840).
pub const MAX_CUSTOM: usize = 4096;

static CUSTOM: OnceLock<Vec<Custom>> = OnceLock::new();
static BUILT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Say which blocks plugins add. This has to happen before the registry is first used,
/// because every table is built once from it: false when that is too late, or when it
/// was said before.
pub fn install_custom(list: Vec<Custom>) -> bool {
    !BUILT.load(std::sync::atomic::Ordering::SeqCst) && CUSTOM.set(list).is_ok()
}

/// The blocks plugins add. Tests always run with a few of them, so that every table and
/// every test meets states beyond vanilla's.
fn custom_list() -> &'static [Custom] {
    #[cfg(test)]
    {
        static TEST: [Custom; 5] = [
            // In the order of their ids, as plugin content is.
            Custom {
                name: TEST_CRATE,
                template: "oak_planks",
                hardness: Some(2.5),
                blast_resistance: None,
                emission: None,
                tool: Some("axe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/crate",
                turn: Turn::Facing,
                look: Look::Solid,
            },
            Custom {
                name: TEST_STONE,
                template: "stone",
                hardness: Some(3.0),
                blast_resistance: Some(9.0),
                emission: Some(7),
                tool: Some("pickaxe"),
                tier: 2,
                requires_tool: true,
                loot: "flint_test:blocks/glow_stone",
                turn: Turn::Fixed,
                look: Look::Solid,
            },
            Custom {
                name: TEST_PLANKS,
                template: "oak_planks",
                hardness: None,
                blast_resistance: None,
                emission: None,
                tool: Some("axe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/planks",
                turn: Turn::Fixed,
                look: Look::Solid,
            },
            Custom {
                name: TEST_SHAFT,
                template: "oak_planks",
                hardness: None,
                blast_resistance: None,
                emission: None,
                tool: Some("axe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/shaft",
                turn: Turn::Axis,
                look: Look::Unseen,
            },
            Custom {
                name: TEST_WINDOW,
                template: "iron_block",
                hardness: None,
                blast_resistance: None,
                emission: None,
                tool: Some("pickaxe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/window",
                turn: Turn::Fixed,
                look: Look::SeeThrough,
            },
        ];
        &TEST
    }
    #[cfg(not(test))]
    CUSTOM.get().map_or(&[], |v| v.as_slice())
}

/// The plugin blocks every test build has: a stone-like one that glows, a copy of oak
/// planks, and a crate that faces the way it was placed.
#[cfg(test)]
pub const TEST_STONE: &str = "flint_test:glow_stone";
#[cfg(test)]
pub const TEST_PLANKS: &str = "flint_test:planks";
/// And one that turns six ways, as a dispenser does.
#[cfg(test)]
pub const TEST_CRATE: &str = "flint_test:crate";
/// One that lies along an axis and is not drawn itself.
#[cfg(test)]
pub const TEST_SHAFT: &str = "flint_test:shaft";
/// And a metal one that can be seen through.
#[cfg(test)]
pub const TEST_WINDOW: &str = "flint_test:window";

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
    /// The collision shape depends on who runs into it (crate::game::collide).
    pub const SHAPE_BY_ENTITY: u16 = 1 << 14;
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
    /// Vanilla's blocks, then the ones plugins add.
    pub blocks: Vec<BlockDef>,
    /// How many of `blocks` are vanilla's, and how many states those have.
    pub vanilla_blocks: usize,
    pub vanilla_states: usize,
    /// For each plugin state, in order: its template's state.
    state_templates: Vec<u16>,
    /// And the vanilla state it has the form of: its template's, or `WINDOW`'s when light
    /// goes through it.
    state_forms: Vec<u16>,
    /// For each plugin block, in order: its template's block index.
    block_templates: Vec<u16>,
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
        for name in ["scaffolding", "powder_snow"] {
            let b = &blocks[by_name[name] as usize];
            info[b.base as usize..(b.base + b.state_count()) as usize].iter_mut().for_each(|i| i.flags |= flag::SHAPE_BY_ENTITY);
        }
        // The blocks plugins add: their states after vanilla's, each starting as a copy of
        // their template's.
        BUILT.store(true, std::sync::atomic::Ordering::SeqCst);
        let (vanilla_blocks, vanilla_states) = (blocks.len(), ns);
        let (mut state_templates, mut state_forms, mut block_templates) = (Vec::new(), Vec::new(), Vec::new());
        let window = by_name.get(WINDOW).map(|&i| blocks[i as usize].base);
        for c in custom_list() {
            let template = by_name.get(c.template).map(|&i| &blocks[i as usize]).filter(|b| (b.base as usize) < vanilla_states && b.props.is_empty());
            let Some(template) = template else {
                log::error!("Block {} is left out: its template {} is not a vanilla block with one state", c.name, c.template);
                continue;
            };
            if by_name.contains_key(c.name) || !c.name.contains(':') || state_templates.len() + c.turn.states() > MAX_CUSTOM {
                log::error!("Block {} is left out: its name is taken or has no namespace, or there are too many blocks", c.name);
                continue;
            }
            let (base, t_state, t_block) = (info.len() as u16, template.base, by_name[c.template]);
            let mut facts = info[t_state as usize];
            facts.hardness = c.hardness.unwrap_or(facts.hardness);
            facts.emission = c.emission.unwrap_or(facts.emission).min(15);
            let form = window.filter(|_| c.look.open()).unwrap_or(t_state);
            if c.look.open() {
                let w = info[form as usize];
                facts.flags = w.flags & !flag::SKYLIGHT_DOWN | facts.flags & flag::FLAMMABLE_LAVA;
                (facts.dampening, facts.shape) = (1, w.shape);
            }
            facts.flags = if c.requires_tool { facts.flags | flag::REQUIRES_TOOL } else { facts.flags & !flag::REQUIRES_TOOL };
            for _ in 0..c.turn.states() {
                info.push(facts);
                state_block.push(blocks.len() as u16);
                state_templates.push(t_state);
                state_forms.push(form);
            }
            let (props, default) = match c.turn.property() {
                Some((name, values, default)) => (vec![Property { name, values: values.to_vec() }], base + default as u16),
                None => (Vec::new(), base),
            };
            by_name.insert(c.name, blocks.len() as u16);
            blocks.push(BlockDef { name: c.name, base, default, props });
            block_templates.push(t_block);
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
        Registry {
            blocks,
            vanilla_blocks,
            vanilla_states,
            state_templates,
            state_forms,
            block_templates,
            by_name,
            state_block,
            info,
            shapes,
            biomes,
            biome_by_name,
        }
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

    /// Every state there is: vanilla's and one for each block plugins add.
    #[inline]
    pub fn state_count(&self) -> usize {
        self.info.len()
    }

    /// Whether a state belongs to a block a plugin added.
    #[inline]
    pub fn is_custom(&self, state: u16) -> bool {
        state as usize >= self.vanilla_states
    }

    /// The blocks plugins added, in order (block index `vanilla_blocks + i`; their states
    /// follow each other from `vanilla_states` on), each with its template's state and
    /// block index.
    pub fn custom(&self) -> impl Iterator<Item = (&'static Custom, u16, u16)> + '_ {
        // Left-out entries keep the two lists apart, so pair them by name.
        self.blocks[self.vanilla_blocks..].iter().zip(&self.block_templates).map(|(b, &t)| {
            let custom = custom_list().iter().find(|c| c.name == b.name).expect("a plugin block");
            (custom, self.state_templates[b.base as usize - self.vanilla_states], t)
        })
    }

    /// The vanilla state a plugin block's state was copied from (None for vanilla states).
    #[inline]
    pub fn template_of(&self, state: u16) -> Option<u16> {
        self.state_templates.get((state as usize).checked_sub(self.vanilla_states)?).copied()
    }

    /// The vanilla state a plugin block's state has the form of (None for vanilla
    /// states): what light, support, mobs and suffocation make of it.
    #[inline]
    pub fn form_of(&self, state: u16) -> Option<u16> {
        self.state_forms.get((state as usize).checked_sub(self.vanilla_states)?).copied()
    }

    /// Give a table with one row per vanilla state a row for each plugin state too: a
    /// copy of its template's. Every such table needs this once, where it is built.
    pub fn extend_states<T: Clone>(&self, rows: &mut Vec<T>) {
        self.extend_by(&self.state_templates, rows);
    }

    /// The same for a table about the form of blocks (see `form_of`).
    pub fn extend_forms<T: Clone>(&self, rows: &mut Vec<T>) {
        self.extend_by(&self.state_forms, rows);
    }

    fn extend_by<T: Clone>(&self, from: &[u16], rows: &mut Vec<T>) {
        debug_assert_eq!(rows.len(), self.vanilla_states, "a per-state table of another size");
        rows.truncate(self.vanilla_states);
        for &state in from {
            let row = rows[state as usize].clone();
            rows.push(row);
        }
    }

    /// The same for a table with one row per vanilla block.
    pub fn extend_blocks<T: Clone>(&self, rows: &mut Vec<T>) {
        debug_assert_eq!(rows.len(), self.vanilla_blocks, "a per-block table of another size");
        rows.truncate(self.vanilla_blocks);
        for &block in &self.block_templates {
            let row = rows[block as usize].clone();
            rows.push(row);
        }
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

    #[test]
    fn plugin_blocks_come_after_vanilla_as_copies_of_their_template() {
        let r = registry();
        // The crate turns six ways: six states, before the others' one each (ids in order).
        assert_eq!((r.vanilla_states, r.state_count()), (ids::JAVA_STATE_COUNT, ids::JAVA_STATE_COUNT + 12));
        let glow = r.state(TEST_STONE, |_| None).unwrap();
        let planks = r.state(TEST_PLANKS, |_| None).unwrap();
        assert_eq!((glow as usize, planks as usize), (ids::JAVA_STATE_COUNT + 6, ids::JAVA_STATE_COUNT + 7));
        assert!(r.is_custom(glow) && !r.is_custom(ids::STONE));
        assert_eq!(r.template_of(glow), Some(ids::STONE));
        assert_eq!(r.template_of(ids::STONE), None);
        // Its own name, hardness and light; the rest is the template's.
        let (b, stone) = (r.block_of(glow), r.info(ids::STONE));
        assert_eq!((b.name, b.id().as_ref(), b.state_count()), (TEST_STONE, TEST_STONE, 1));
        assert_eq!(r.block_of(ids::STONE).id(), "minecraft:stone");
        assert_eq!((r.info(glow).hardness, r.info(glow).emission), (3.0, 7));
        assert_eq!((r.info(glow).flags, r.info(glow).shape, r.info(glow).dampening), (stone.flags | flag::REQUIRES_TOOL, stone.shape, stone.dampening));
        assert!(!r.info(planks).has(flag::REQUIRES_TOOL));
        let oak = r.block("oak_planks").unwrap().default;
        assert_eq!(
            r.custom().map(|(c, s, _)| (c.name, s)).collect::<Vec<_>>(),
            [(TEST_CRATE, oak), (TEST_STONE, ids::STONE), (TEST_PLANKS, oak), (TEST_SHAFT, oak), (TEST_WINDOW, r.block("iron_block").unwrap().default)]
        );
        assert_eq!(r.props(glow).count(), 0);
        assert_eq!(r.block_index(planks) as usize, r.vanilla_blocks + 2);
        // A block that turns has vanilla's property for it, with vanilla's values in
        // vanilla's order, so commands, saves and the placing code know it.
        let values = |name: &str, prop: &str| r.block(name).unwrap().props.iter().find(|p| p.name == prop).unwrap().values.clone();
        assert_eq!(Turn::Facing.property().unwrap().1, values("dispenser", "facing"));
        assert_eq!(Turn::Horizontal.property().unwrap().1, values("furnace", "facing"));
        assert_eq!(Turn::Axis.property().unwrap().1, values("oak_log", "axis"));
        let krate = r.block(TEST_CRATE).unwrap();
        assert_eq!((krate.base as usize, krate.state_count(), krate.default), (ids::JAVA_STATE_COUNT, 6, krate.base));
        assert_eq!(r.prop(krate.default, "facing"), Some("north"));
        let up = r.state(TEST_CRATE, |k| (k == "facing").then_some("up")).unwrap();
        assert_eq!((up - krate.base, r.block_of(up).name, r.template_of(up)), (4, TEST_CRATE, Some(oak)));
        assert_eq!(r.info(up).hardness, 2.5);
        // A block light goes through has glass's form, and takes from light what leaves do.
        let glass = r.block("glass").unwrap().default;
        for (name, burns) in [(TEST_SHAFT, true), (TEST_WINDOW, false)] {
            let s = r.block(name).unwrap().default;
            let i = r.info(s);
            assert_eq!((r.form_of(s), i.dampening, i.shape), (Some(glass), 1, stone.shape), "{name}");
            assert_eq!(i.flags, flag::SOLID | if burns { flag::FLAMMABLE_LAVA } else { 0 }, "{name}");
        }
        assert_eq!((r.form_of(glow), r.form_of(glass)), (Some(ids::STONE), None));
        assert_eq!(r.info(r.block(TEST_WINDOW).unwrap().default).hardness, 5.0, "the template's");
        // Tables grow by a copy of the template's row.
        let mut rows: Vec<u32> = (0..r.vanilla_states as u32).collect();
        r.extend_states(&mut rows);
        assert_eq!(rows[glow as usize], ids::STONE as u32);
        assert!((krate.base..krate.base + 6).all(|s| rows[s as usize] == oak as u32));
        let mut per_block: Vec<u32> = (0..r.vanilla_blocks as u32).collect();
        r.extend_blocks(&mut per_block);
        assert_eq!(per_block.len(), r.blocks.len());
        assert_eq!(per_block[r.block_index(glow) as usize], r.block_index(ids::STONE) as u32);
        // Too late to add blocks once the registry is built.
        assert!(!install_custom(Vec::new()));
    }
}
