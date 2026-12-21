//! The entity properties of Mojang's own mobs. Bedrock keeps some of what a mob looks like
//! (a cow's climate, a creaking's state) in named properties instead of actor data. The
//! server lists them once per entity type after StartGame (SyncActorProperty) and then sends
//! their values by index with AddActor and SetActorData. The list below is what Mojang's
//! server 1.26.71 sends, without the properties it keeps to itself.

use crate::game::mob::data::{Synced, Value};
use crate::game::mob::kinds::animal::variant_name;
use crate::game::mob::types_gen::{id as ty, meta as m};
use crate::nbt::{Compound, Tag};
use crate::net::buf::Put;

/// What a property holds.
enum Kind {
    Bool,
    /// A whole number between the two, both included.
    Int(i32, i32),
    /// One of these names, sent as its place in the list.
    Enum(&'static [&'static str]),
}
use Kind::{Bool, Enum, Int};

const CLIMATES: &[&str] = &["temperate", "warm", "cold"];
const WOLF_SOUNDS: &[&str] = &["default", "big", "cute", "grumpy", "mad", "puglin", "sad"];

/// An entity type and its properties, in index order (by name).
type Row = (&'static str, &'static [(&'static str, Kind)]);

static PROPERTIES: &[Row] = &[
    ("armadillo", &[("armadillo_state", Enum(&["unrolled", "rolled_up", "rolled_up_peeking", "rolled_up_relaxing", "rolled_up_unrolling"]))]),
    ("bee", &[("has_nectar", Bool)]),
    ("cat", &[("sound_variant", Enum(&["default", "royal"]))]),
    ("chicken", &[("climate_variant", Enum(CLIMATES)), ("sound_variant", Enum(&["default", "picky"]))]),
    (
        "copper_golem",
        &[
            ("chest_interaction", Enum(&["none", "take", "take_fail", "put", "put_fail"])),
            ("has_flower", Bool),
            ("oxidation_level", Enum(&["unoxidized", "exposed", "weathered", "oxidized"])),
        ],
    ),
    ("cow", &[("climate_variant", Enum(CLIMATES)), ("sound_variant", Enum(&["default", "moody"]))]),
    (
        "creaking",
        &[("creaking_state", Enum(&["neutral", "hostile_observed", "hostile_unobserved", "twitching", "crumbling"])), ("creaking_swaying_ticks", Int(0, 6))],
    ),
    ("egg", &[("climate_variant", Enum(CLIMATES))]),
    ("frostbite", &[("is_ranged_mode", Bool)]),
    ("happy_ghast", &[("can_move", Bool)]),
    ("pig", &[("climate_variant", Enum(CLIMATES)), ("sound_variant", Enum(&["default", "big", "mini"]))]),
    (
        "sulfur_cube",
        &[(
            "sulfur_cube_archetype",
            Enum(&[
                "none",
                "bouncy",
                "regular",
                "slow_bouncy",
                "slow_flat",
                "fast_flat",
                "light",
                "fast_sliding",
                "slow_sliding",
                "sticky",
                "high_resistance",
                "explosive",
                "hot",
                "cold",
            ]),
        )],
    ),
    ("wolf", &[("sound_variant", Enum(WOLF_SOUNDS))]),
    ("zombie_nautilus", &[("variant", Enum(&["default", "coral"]))]),
];

/// The SyncActorProperty bodies: one entity type each.
pub fn definitions() -> impl Iterator<Item = Compound> {
    PROPERTIES.iter().map(|(ty, props)| {
        let list = props.iter().map(|(name, kind)| {
            let mut c = Compound::new();
            c.insert("name", Tag::String(format!("minecraft:{name}")));
            match kind {
                Int(min, max) => {
                    c.insert("type", Tag::Int(0));
                    c.insert("min", Tag::Int(*min));
                    c.insert("max", Tag::Int(*max));
                }
                Bool => {
                    c.insert("type", Tag::Int(2));
                }
                Enum(names) => {
                    c.insert("type", Tag::Int(3));
                    c.insert("enum", Tag::List(8, names.iter().map(|n| Tag::String((*n).into())).collect()));
                }
            }
            Tag::Compound(c)
        });
        let mut c = Compound::new();
        c.insert("properties", Tag::List(10, list.collect()));
        c.insert("type", Tag::String(format!("minecraft:{ty}")));
        c
    })
}

/// A `climate_variant` from one of Java's variant registries.
fn climate(d: &Synced, registry: &str, id: u8) -> i32 {
    match variant_name(registry, d.get(id).as_int()) {
        Some("warm") => 1,
        Some("cold") => 2,
        _ => 0,
    }
}

/// A `sound_variant`: Java's name for it, but the first is "default" (Java: classic).
fn voice(d: &Synced, registry: &str, id: u8, names: &[&str]) -> i32 {
    let java = variant_name(registry, d.get(id).as_int()).unwrap_or("classic");
    names.iter().position(|n| *n == java).unwrap_or(0) as i32
}

/// What a sulfur cube with this item inside is on Bedrock (0 for an empty one).
fn archetype_index(item: u16) -> i32 {
    let Some(a) = crate::game::mob::kinds::sulfur_cube::archetype(item).filter(|_| item != 0) else { return 0 };
    PROPERTIES
        .iter()
        .find(|(name, _)| *name == "sulfur_cube")
        .and_then(|(_, p)| match &p[0].1 {
            Enum(names) => names.iter().position(|n| *n == a.name),
            _ => None,
        })
        .unwrap_or(0) as i32
}

/// The property values of a mob, as AddActor and SetActorData carry them.
pub fn write(b: &mut Vec<u8>, d: &Synced) {
    let (ints, n) = values(d);
    b.uvar(n as u32);
    for (i, v) in ints[..n].iter().enumerate() {
        b.uvar(i as u32);
        b.zz32(*v);
    }
    b.uvar(0); // float properties: none of Mojang's own mobs has one
}

/// The values in index order, and how many there are.
fn values(d: &Synced) -> ([i32; 3], usize) {
    match d.ty {
        ty::COW => ([climate(d, "cow_variant", m::COW_VARIANT), voice(d, "cow_sound_variant", m::COW_SOUND_VARIANT, &["classic", "moody"]), 0], 2),
        ty::PIG => {
            let sound = voice(d, "pig_sound_variant", m::PIG_SOUND_VARIANT, &["classic", "big", "mini"]);
            ([climate(d, "pig_variant", m::PIG_VARIANT), sound, 0], 2)
        }
        ty::CHICKEN => {
            let sound = voice(d, "chicken_sound_variant", m::CHICKEN_SOUND_VARIANT, &["classic", "picky"]);
            ([climate(d, "chicken_variant", m::CHICKEN_VARIANT), sound, 0], 2)
        }
        ty::CAT => ([voice(d, "cat_sound_variant", m::CAT_SOUND_VARIANT, &["classic", "royal"]), 0, 0], 1),
        ty::WOLF => {
            // Java's angry wolves are Bedrock's mad ones.
            let java = ["classic", "big", "cute", "grumpy", "angry", "puglin", "sad"];
            ([voice(d, "wolf_sound_variant", m::WOLF_SOUND_VARIANT, &java), 0, 0], 1)
        }
        ty::ZOMBIE_NAUTILUS => {
            let coral = variant_name("zombie_nautilus_variant", d.get(m::ZOMBIE_NAUTILUS_VARIANT).as_int()) == Some("warm");
            ([coral as i32, 0, 0], 1)
        }
        ty::EGG => {
            let hatches = match d.get(m::THROWABLE_ITEM_PROJECTILE_ITEM_STACK) {
                Value::Item(i) if i.info().name == "brown_egg" => 1,
                Value::Item(i) if i.info().name == "blue_egg" => 2,
                _ => 0,
            };
            ([hatches, 0, 0], 1)
        }
        ty::FROSTBITE => ([d.ranged as i32, 0, 0], 1),
        ty::SULFUR_CUBE => ([archetype_index(d.swallowed), 0, 0], 1),
        _ => ([0; 3], 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_match_the_definitions() {
        for (name, props) in PROPERTIES {
            assert!(props.windows(2).all(|w| w[0].0 < w[1].0), "{name}: index order is name order");
        }
        assert_eq!(definitions().count(), PROPERTIES.len());
        for (i, t) in crate::game::mob::types_gen::TYPES.iter().enumerate() {
            let (_, n) = values(&Synced::new(i as u16));
            let listed = PROPERTIES.iter().find(|(name, _)| *name == t.name).map_or(0, |(_, p)| p.len());
            assert!(n == 0 || n == listed, "{}: {n} values for {listed} properties", t.name);
        }
    }

    #[test]
    fn animals_show_their_climate_and_voice() {
        use crate::game::mob::kinds::animal::variant_id;
        let mut d = crate::game::mob::data::Data::new(ty::COW);
        d.set_int(m::COW_VARIANT, variant_id("cow_variant", "cold").unwrap());
        d.set_int(m::COW_SOUND_VARIANT, variant_id("cow_sound_variant", "moody").unwrap());
        assert_eq!(values(&d.snapshot()), ([2, 1, 0], 2));
    }
}
