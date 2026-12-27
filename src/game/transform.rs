//! Block transformers (vanilla 26.4.1 `BlockTransformer`, data/minecraft/block_transformer):
//! what an axe, hoe, shovel or honeycomb turns a block into, read from the vanilla data.
//! The block state providers and predicates are the worldgen ones, asked about the live world.

use super::enchant_fx::Heard;
use crate::world::worldgen::feature::level::P;
use crate::world::worldgen::feature::predicate::strip;
use crate::world::worldgen::feature::state::{self, StateP};
use crate::world::worldgen::feature::survive::View;
use crate::world::worldgen::rand::Random;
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
    pub sound: Option<Heard>,
    pub particle: Particle,
    /// Clicked faces this entry ignores, as bits by direction (down = 1, up = 2...).
    pub disallowed_faces: u8,
    pub loot: Option<String>,
    /// Drops pop out of the clicked face (`clicked_face`) rather than the middle (the
    /// hoe on rooted dirt).
    pub drop_from_face: bool,
    pub update_from_neighbors: bool,
    /// `transform_type` copper_chest: the other half of a double copper chest also gets
    /// the particles.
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
        sound: v.get("sound").and_then(|x| super::enchant_fx::sound(x).ok()),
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
    pub fn new_state(&self, world: &impl View, dice: &mut Random, p: [i32; 3]) -> Option<u16> {
        self.provider.get_optional(world, dice, P { x: p[0], y: p[1], z: p[2] })
    }

    pub fn allows_face(&self, face: u8) -> bool {
        self.disallowed_faces & (1 << face) == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::registry;
    use crate::world::worldgen::{biome::BiomeId, df::Anchors, feature::level::Hm};

    /// A world of what a function says.
    struct Blocks<F>(F);

    impl<F: Fn(i32) -> u16> View for Blocks<F> {
        fn get(&self, p: P) -> u16 {
            self.0(p.y)
        }
        fn biome(&self, _: P) -> BiomeId {
            unimplemented!()
        }
        fn height_at(&self, _: Hm, _: i32, _: i32) -> i32 {
            0
        }
        fn anchors(&self) -> Anchors {
            unimplemented!()
        }
        fn outside_height(&self, _: i32) -> bool {
            false
        }
        fn raw_brightness(&self, _: P) -> i32 {
            15
        }
    }

    fn turns(t: &Transform, blocks: impl Fn(i32) -> u16) -> Option<u16> {
        t.new_state(&Blocks(blocks), &mut Random::legacy(1), [0, 0, 0])
    }

    #[test]
    fn honeycomb_waxes_copper_keeping_properties() {
        let r = registry();
        let t = transformer("honeycomb");
        assert_eq!(t.len(), 3);
        let copper = r.block("exposed_copper").unwrap().default;
        let waxed = t.iter().find_map(|e| turns(e, |_| copper)).unwrap();
        assert_eq!(r.block_of(waxed).name, "waxed_exposed_copper");
        let door = r.state("copper_door", |k| match k {
            "facing" => Some("east"),
            "open" => Some("true"),
            "half" => Some("upper"),
            _ => None,
        }).unwrap();
        let waxed = t.iter().find_map(|e| turns(e, |_| door)).unwrap();
        assert_eq!(r.block_of(waxed).name, "waxed_copper_door");
        assert_eq!((r.prop(waxed, "facing"), r.prop(waxed, "open"), r.prop(waxed, "half")), (Some("east"), Some("true"), Some("upper")));
        let stone = r.block("stone").unwrap().default;
        assert!(t.iter().all(|e| turns(e, |_| stone).is_none()));
        // The hoe tills only with air above and never from below.
        let hoe = transformer("hoe");
        let dirt = r.block("dirt").unwrap().default;
        let air = r.block("air").unwrap().default;
        assert!(!hoe[0].allows_face(0) && hoe[0].allows_face(1));
        let till = turns(&hoe[0], |y| if y == 0 { dirt } else { air }).unwrap();
        assert_eq!(r.block_of(till).name, "farmland");
        assert!(turns(&hoe[0], |_| dirt).is_none());
    }

    /// Only what is the same property of both blocks goes over: a barrel that looks east is no
    /// stairs that do, because a barrel can also look up.
    #[test]
    fn a_copy_takes_over_the_same_properties_only() {
        use crate::world::worldgen::feature::state::with_properties_of;
        let r = registry();
        let of = |name: &str, props: &[(&str, &'static str)]| r.state(name, |k| props.iter().find(|p| p.0 == k).map(|p| p.1)).unwrap();
        let (stairs, furnace) = (of("oak_stairs", &[]), of("furnace", &[]));
        assert_eq!(with_properties_of(stairs, of("barrel", &[("facing", "east")])), stairs);
        assert_eq!(with_properties_of(stairs, of("furnace", &[("facing", "east"), ("lit", "true")])), of("oak_stairs", &[("facing", "east")]));
        assert_eq!(with_properties_of(furnace, of("oak_stairs", &[("facing", "west"), ("half", "top")])), of("furnace", &[("facing", "west")]));
        assert_eq!(with_properties_of(of("dropper", &[]), of("barrel", &[("facing", "up")])), of("dropper", &[("facing", "up")]));
    }
}
