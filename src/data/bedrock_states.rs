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

/// The network id of the state that Bedrock calls so, or the one of its block that is most like it:
/// files leave properties out, and versions have some that others lack. The second value tells
/// whether it is just that one. None for a block that no Java block becomes.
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
    // (The first of those that fit alike.)
    let mut best: Option<(usize, u32)> = None;
    for &(i, id) in list {
        let fits = b.props.iter().zip(b.state(i as usize)).filter(|(p, v)| states.iter().any(|s| s.0 == p.name && same(v, s.1))).count();
        if best.is_none_or(|b| fits > b.0) {
            best = Some((fits, id));
        }
    }
    best.map(|(fits, id)| (id, fits == states.len() && fits == b.props.len()))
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
}
