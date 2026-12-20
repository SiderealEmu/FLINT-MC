//! Block transformers (vanilla 26.4.1 `BlockTransformer`, data/minecraft/block_transformer):
//! what an axe, hoe, shovel or honeycomb turns a block into, read from the vanilla data.
//! The block state providers and predicates are parsed with the worldgen ones and tested
//! here against the live world.

use crate::world::worldgen::feature::predicate::{BlockPred, strip};
use crate::world::worldgen::feature::state::{self, StateP, with_properties_of};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Particles a transform shows (`TransformParticle`): Java and Bedrock level events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Particle {
    None,
    Scrape,
    WaxOn,
    WaxOff,
}

impl Particle {
    pub fn level_events(self) -> Option<(i32, i32)> {
        match self {
            Particle::None => None,
            Particle::Scrape => Some((3005, 2032)),
            Particle::WaxOn => Some((3003, 2030)),
            Particle::WaxOff => Some((3004, 2031)),
        }
    }
}

/// One entry of a transformer (`BlockTransformData`).
pub struct Transform {
    provider: Arc<StateP>,
    /// Java sound id without "minecraft:".
    pub sound: Option<String>,
    pub particle: Particle,
    /// Clicked faces this entry ignores, as bits by direction (down = 1, up = 2...).
    pub disallowed_faces: u8,
    pub loot: Option<String>,
    /// Drops pop out of the clicked face (`clicked_face`) rather than the middle (the
    /// hoe on rooted dirt; for players' tools).
    #[allow(dead_code)]
    pub drop_from_face: bool,
    pub update_from_neighbors: bool,
    /// `transform_type` copper_chest: the other half of a double copper chest also gets
    /// the particles.
    #[allow(dead_code)]
    pub copper_chest: bool,
    pub consume_on_use: bool,
    pub item_damage: i32,
}

const DIR_NAMES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];

fn parse(v: &Value) -> Option<Transform> {
    let s = |k: &str| v.get(k).and_then(|x| x.as_str());
    let b = |k: &str, d: bool| v.get(k).and_then(|x| x.as_bool()).unwrap_or(d);
    let mut faces = 0u8;
    for f in v.get("disallowed_faces").and_then(|x| x.as_array()).into_iter().flatten() {
        if let Some(i) = DIR_NAMES.iter().position(|n| Some(*n) == f.as_str()) {
            faces |= 1 << i;
        }
    }
    Some(Transform {
        provider: state::provider(v.get("block_state_provider")?).ok()?,
        sound: s("sound").map(|x| strip(x).to_string()),
        particle: match s("particle") {
            Some("scrape") => Particle::Scrape,
            Some("wax_on") => Particle::WaxOn,
            Some("wax_off") => Particle::WaxOff,
            _ => Particle::None,
        },
        disallowed_faces: faces,
        loot: s("loot").map(|x| strip(x).to_string()),
        drop_from_face: s("drop_strategy") == Some("clicked_face"),
        update_from_neighbors: b("update_from_neighbors", true),
        copper_chest: s("transform_type") == Some("copper_chest"),
        consume_on_use: b("consume_on_use", true),
        item_damage: v.get("item_damage_per_use").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
    })
}

/// A transformer by id ("honeycomb", "axe"...), parsed once; empty if unknown.
pub fn transformer(id: &str) -> &'static [Transform] {
    static ALL: OnceLock<HashMap<String, Vec<Transform>>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let mut m = HashMap::new();
        for path in crate::data::items::datapack_list("block_transformer/") {
            let Some(Value::Array(list)) = crate::data::items::datapack_json(path) else { continue };
            let name = path.trim_start_matches("block_transformer/").to_string();
            m.insert(name, list.iter().filter_map(parse).collect());
        }
        m
    });
    all.get(strip(id)).map_or(&[], |v| v.as_slice())
}

impl Transform {
    /// The state this entry turns the block at `p` into (`getOptionalState`), if any.
    pub fn new_state(&self, get: &dyn Fn([i32; 3]) -> u16, p: [i32; 3]) -> Option<u16> {
        eval(&self.provider, get, p)
    }

    pub fn allows_face(&self, face: u8) -> bool {
        self.disallowed_faces & (1 << face) == 0
    }
}

fn eval(sp: &StateP, get: &dyn Fn([i32; 3]) -> u16, p: [i32; 3]) -> Option<u16> {
    match sp {
        StateP::Simple(s) => Some(*s),
        StateP::RuleBased(fallback, rules) => {
            for (pred, then) in rules {
                if test(pred, get, p) {
                    if let Some(s) = eval(then, get, p) {
                        return Some(s);
                    }
                }
            }
            fallback.as_ref().and_then(|f| eval(f, get, p))
        }
        StateP::Copy(src) => eval(src, get, p).map(|s| with_properties_of(s, get(p))),
        // Transformers use no random or noise providers.
        _ => None,
    }
}

fn test(pred: &BlockPred, get: &dyn Fn([i32; 3]) -> u16, p: [i32; 3]) -> bool {
    match pred {
        BlockPred::True => true,
        BlockPred::Not(b) => !test(b, get, p),
        BlockPred::AllOf(v) => v.iter().all(|b| test(b, get, p)),
        BlockPred::AnyOf(v) => v.iter().any(|b| test(b, get, p)),
        BlockPred::Blocks(off, set) => set.contains(get([p[0] + off.x, p[1] + off.y, p[2] + off.z])),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::registry;

    #[test]
    fn honeycomb_waxes_copper_keeping_properties() {
        let r = registry();
        let t = transformer("honeycomb");
        assert_eq!(t.len(), 3);
        let copper = r.block("exposed_copper").unwrap().default;
        let get = |_: [i32; 3]| copper;
        let waxed = t.iter().find_map(|e| e.new_state(&get, [0, 0, 0])).unwrap();
        assert_eq!(r.block_of(waxed).name, "waxed_exposed_copper");
        let door = r.state("copper_door", |k| match k {
            "facing" => Some("east"),
            "open" => Some("true"),
            "half" => Some("upper"),
            _ => None,
        }).unwrap();
        let get = |_: [i32; 3]| door;
        let waxed = t.iter().find_map(|e| e.new_state(&get, [0, 0, 0])).unwrap();
        assert_eq!(r.block_of(waxed).name, "waxed_copper_door");
        assert_eq!((r.prop(waxed, "facing"), r.prop(waxed, "open"), r.prop(waxed, "half")), (Some("east"), Some("true"), Some("upper")));
        let stone = r.block("stone").unwrap().default;
        assert!(t.iter().all(|e| e.new_state(&|_| stone, [0, 0, 0]).is_none()));
        // The hoe tills only with air above and never from below.
        let hoe = transformer("hoe");
        let dirt = r.block("dirt").unwrap().default;
        let air = r.block("air").unwrap().default;
        assert!(!hoe[0].allows_face(0) && hoe[0].allows_face(1));
        let till = hoe[0].new_state(&|q| if q[1] == 0 { dirt } else { air }, [0, 0, 0]).unwrap();
        assert_eq!(r.block_of(till).name, "farmland");
        assert!(hoe[0].new_state(&|_| dirt, [0, 0, 0]).is_none());
    }
}
