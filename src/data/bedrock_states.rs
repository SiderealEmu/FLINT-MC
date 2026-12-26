//! Java block states spelled out as Bedrock names them (`{name, states, version}`), for the
//! packets that do not take the network id. From `assets/bedrock_states.z`
//! (tools/gen_bedrock_state_names.py).

use super::{blocks::registry, java_to_bedrock};
use crate::nbt::{Compound, Tag};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::OnceLock;

/// The version Mojang's server 1.26.71 stamps block states with.
pub const VERSION: i32 = 18_168_865;

struct Prop {
    name: &'static str,
    values: Vec<Tag>,
}

struct Block {
    name: String,
    props: Vec<Prop>,
}

impl Block {
    /// State number `i`: the values counted with the last property fastest.
    fn state(&self, mut i: usize) -> Vec<&Tag> {
        let mut out: Vec<&Tag> = self
            .props
            .iter()
            .rev()
            .map(|p| {
                let v = &p.values[i % p.values.len()];
                i /= p.values.len();
                v
            })
            .collect();
        out.reverse();
        out
    }

    /// The network id: FNV-1a over the little-endian NBT `{name, states}`.
    fn hash(&self, i: usize) -> u32 {
        fn text(d: &mut Vec<u8>, s: &str) {
            d.extend_from_slice(&(s.len() as u16).to_le_bytes());
            d.extend_from_slice(s.as_bytes());
        }
        let mut d = vec![0x0a, 0, 0, 8];
        text(&mut d, "name");
        text(&mut d, &self.name);
        d.push(0x0a);
        text(&mut d, "states");
        for (p, v) in self.props.iter().zip(self.state(i)) {
            d.push(match v {
                Tag::Byte(_) => 1,
                Tag::Int(_) => 3,
                _ => 8,
            });
            text(&mut d, p.name);
            match v {
                Tag::Byte(b) => d.push(*b as u8),
                Tag::Int(n) => d.extend_from_slice(&n.to_le_bytes()),
                Tag::String(s) => text(&mut d, s),
                _ => unreachable!(),
            }
        }
        d.extend_from_slice(&[0, 0]);
        d.iter().fold(0x811c_9dc5u32, |h, &b| (h ^ b as u32).wrapping_mul(0x0100_0193))
    }
}

/// The blocks, and which block and state number each network id is.
fn table() -> &'static (Vec<Block>, HashMap<u32, (u16, u16)>) {
    static T: OnceLock<(Vec<Block>, HashMap<u32, (u16, u16)>)> = OnceLock::new();
    T.get_or_init(|| {
        let mut s = String::new();
        flate2::read::ZlibDecoder::new(&include_bytes!("../../assets/bedrock_states.z")[..]).read_to_string(&mut s).expect("bedrock_states.z");
        let text: &'static str = s.leak();
        let wanted: HashSet<u32> = java_to_bedrock().iter().copied().collect();
        let mut ids = HashMap::with_capacity(wanted.len());
        let mut blocks = Vec::new();
        for line in text.lines() {
            let mut f = line.split('|');
            let name = format!("minecraft:{}", f.next().unwrap());
            let props = f
                .map(|p| {
                    let (rest, values) = p.rsplit_once(':').unwrap();
                    let (name, ty) = rest.rsplit_once(':').unwrap();
                    let values = values
                        .split(',')
                        .map(|v| match ty {
                            "b" => Tag::Byte(v.parse().unwrap()),
                            "i" => Tag::Int(v.parse().unwrap()),
                            _ => Tag::String(v.into()),
                        })
                        .collect();
                    Prop { name, values }
                })
                .collect();
            let b = Block { name, props };
            for i in 0..b.props.iter().map(|p| p.values.len()).product() {
                let h = b.hash(i);
                if wanted.contains(&h) {
                    ids.insert(h, (blocks.len() as u16, i as u16));
                }
            }
            blocks.push(b);
        }
        (blocks, ids)
    })
}

/// A Java state's block as Bedrock writes it in NBT, a plugin's block included; None for a
/// block Bedrock does not have.
pub fn named(state: u16) -> Option<Compound> {
    let r = registry();
    let mut states = Compound::new();
    let name = if r.is_custom(state) {
        for (k, v) in r.bedrock_props(state) {
            states.insert(format!("flint:{k}"), Tag::String(v.into()));
        }
        r.block_of(state).name.to_string()
    } else {
        let (blocks, ids) = table();
        let &(b, i) = ids.get(&java_to_bedrock()[state as usize])?;
        let b = &blocks[b as usize];
        for (p, v) in b.props.iter().zip(b.state(i as usize)) {
            states.insert(p.name, v.clone());
        }
        b.name.clone()
    };
    let mut c = Compound::new();
    c.insert("name", Tag::String(name));
    c.insert("states", Tag::Compound(states));
    c.insert("version", Tag::Int(VERSION));
    Some(c)
}

/// What a property has where nobody says it: the first of its values, but for these blocks
/// (`BlockPermutation.resolve` of every block on Mojang's server 1.26.71).
const UNSAID: [(&str, &str, &[&str]); 10] = [
    ("minecraft:block_face", "up", &["amethyst_cluster", "large_amethyst_bud", "medium_amethyst_bud", "small_amethyst_bud", "ice_crystal"]),
    (
        "minecraft:cardinal_direction",
        "north",
        &[
            "chest",
            "trapped_chest",
            "ender_chest",
            "copper_chest",
            "exposed_copper_chest",
            "weathered_copper_chest",
            "oxidized_copper_chest",
            "waxed_copper_chest",
            "waxed_exposed_copper_chest",
            "waxed_weathered_copper_chest",
            "waxed_oxidized_copper_chest",
            "stonecutter_block",
        ],
    ),
    ("minecraft:cardinal_direction", "east", &["small_dripleaf_block"]),
    ("upper_block_bit", "1", &["small_dripleaf_block"]),
    ("big_dripleaf_head", "1", &["big_dripleaf"]),
    ("hanging", "1", &["pointed_dripstone", "sulfur_spike", "icicle", "suspicious_sand", "suspicious_gravel"]),
    ("huge_mushroom_bits", "14", &["brown_mushroom_block", "red_mushroom_block"]),
    ("huge_mushroom_bits", "15", &["mushroom_stem"]),
    ("multi_face_direction_bits", "63", &["glow_lichen"]),
    // (There it is `unknown`, which Java has no word for: they stand on the ground.)
    ("torch_facing_direction", "top", &["torch", "soul_torch", "copper_torch", "redstone_torch", "unlit_redstone_torch"]),
];

/// The network id of the state that Bedrock calls so, or the one of its block that is most like it:
/// files leave properties out, which have their usual values then, and versions have some that others
/// lack. The second value tells whether all that was said fits. None for a block that no Java block
/// becomes.
pub fn closest(name: &str, states: &[(&str, &str)]) -> Option<(u32, bool)> {
    type Named = HashMap<&'static str, Vec<(u16, u32)>>;
    static T: OnceLock<Named> = OnceLock::new();
    let (blocks, ids) = table();
    let named = T.get_or_init(|| {
        let mut t: Named = HashMap::new();
        for (&id, &(b, i)) in ids {
            t.entry(blocks[b as usize].name.as_str()).or_default().push((i, id));
        }
        t.values_mut().for_each(|v| v.sort_unstable());
        t
    });
    let same = |v: &Tag, s: &str| match v {
        Tag::String(v) => v == s,
        v => v.as_i64().is_some_and(|n| s.parse() == Ok(n)),
    };
    let list = named.get(name)?;
    let b = &blocks[ids[&list[0].1].0 as usize];
    let plain = name.strip_prefix("minecraft:").unwrap_or(name);
    let unsaid: Vec<Option<&str>> = b.props.iter().map(|p| UNSAID.iter().find(|u| u.0 == p.name && u.2.contains(&plain)).map(|u| u.1)).collect();
    let said: Vec<_> = states.iter().filter(|s| s.1 != "unknown").collect();
    // How many of the values said it has, and how many of the usual ones.
    let mut best: Option<((usize, usize), u32)> = None;
    for &(i, id) in list {
        let (mut fits, mut usual) = (0, 0);
        for ((p, v), unsaid) in b.props.iter().zip(b.state(i as usize)).zip(&unsaid) {
            match said.iter().find(|s| s.0 == p.name) {
                Some(s) => fits += same(v, s.1) as usize,
                None => usual += unsaid.map_or(*v == p.values[0], |u| same(v, u)) as usize,
            }
        }
        // (The first of those that fit alike.)
        if best.is_none_or(|b| (fits, usual) > b.0) {
            best = Some(((fits, usual), id));
        }
    }
    best.map(|((fits, _), id)| (id, fits == said.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every vanilla state Bedrock has is spelled out.
    #[test]
    fn every_state_has_a_name() {
        let r = registry();
        let unknown = 0xffff_fffe;
        for s in 0..r.vanilla_states {
            assert!(named(s as u16).is_some() || java_to_bedrock()[s as usize] == unknown, "{}", r.block_of(s as u16).name);
        }
        let log = r.state("oak_log", |k| (k == "axis").then_some("x")).unwrap();
        let c = named(log).unwrap();
        assert_eq!(c.str("name"), Some("minecraft:oak_log"));
        assert_eq!(c.compound("states").and_then(|s| s.str("pillar_axis")), Some("x"));
        // A plugin's block with all it says of itself, but for the water it stands in.
        let bin = r.state("flint_test:wood_bin", |k| Some(if k == "facing" { "east" } else { "true" })).unwrap();
        let states = named(bin).unwrap().compound("states").cloned().unwrap();
        assert_eq!((states.str("flint:facing"), states.str("flint:lit")), (Some("east"), Some("true")));
        let window = named(r.state("flint_test:window", |_| Some("true")).unwrap()).unwrap();
        assert!(window.compound("states").unwrap().get("flint:waterlogged").is_none());
    }

    /// Who names a block leaves out what is as usual, as Mojang's server takes it.
    #[test]
    fn what_is_not_said_is_as_usual() {
        let r = registry();
        let id = |name: &str, props: &[(&str, &str)]| {
            let s = r.block(name).unwrap().default;
            java_to_bedrock()[props.iter().fold(s, |s, (k, v)| r.with_prop(s, k, v)) as usize]
        };
        let is = |name: &str, states: &[(&str, &str)]| closest(&format!("minecraft:{name}"), states);
        let stairs = [("facing", "west"), ("half", "bottom"), ("shape", "straight")];
        assert_eq!(is("oak_stairs", &[("weirdo_direction", "1")]), Some((id("oak_stairs", &stairs), true)));
        assert_eq!(
            is("oak_stairs", &[("weirdo_direction", "1"), ("minecraft:corner", "none"), ("upside_down_bit", "0")]).unwrap().0,
            id("oak_stairs", &stairs)
        );
        assert_eq!(is("oak_log", &[]), Some((id("oak_log", &[("axis", "y")]), true)));
        assert_eq!(is("chest", &[]), Some((id("chest", &[("facing", "north")]), true)));
        assert_eq!(is("furnace", &[]), Some((id("furnace", &[("facing", "south")]), true)));
        assert_eq!(is("amethyst_cluster", &[]), Some((id("amethyst_cluster", &[("facing", "up")]), true)));
        assert_eq!(is("glow_lichen", &[]).unwrap().0, id("glow_lichen", &["up", "down", "north", "south", "west", "east"].map(|side| (side, "true"))));
        for name in ["torch", "soul_torch", "redstone_torch"] {
            assert_eq!([&[][..], &[("torch_facing_direction", "unknown")]].map(|states| is(name, states)), [Some((id(name, &[]), true)); 2], "{name}");
        }
        // What it does not have, or no such value, is told.
        assert_eq!(is("oak_log", &[("wood_type", "birch")]), Some((id("oak_log", &[("axis", "y")]), false)));
        assert_eq!(is("oak_log", &[("pillar_axis", "up")]), Some((id("oak_log", &[("axis", "y")]), false)));
        assert_eq!(is("no_such_block", &[]), None);
    }
}
