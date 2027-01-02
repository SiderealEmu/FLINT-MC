//! Entity properties: what Mojang's Bedrock server tells of some mobs outside their
//! metadata (a cow's climate, a bee's nectar, a creaking's state...). Each entity type's
//! properties are defined once after StartGame (SyncActorProperty); AddActor and
//! SetActorData then carry their values, all of them whole numbers, by their place in the
//! definition. The definitions are those BDS 1.26.71 sends, name by name.

use crate::data::items;
use crate::game::mob::data::{Synced, Value};
use crate::game::mob::kinds::animal::variant_name;
use crate::game::mob::types_gen::{id as ty, meta as m};
use crate::nbt::{Compound, Tag};
use crate::net::buf::Put;

/// What a property may hold.
enum Kind {
    Range(i32, i32),
    Bool,
    Enum(&'static [&'static str]),
}
use Kind::*;

const CLIMATES: &[&str] = &["temperate", "warm", "cold"];

/// (entity type, its properties).
const DEFINITIONS: &[(&str, &[(&str, Kind)])] = &[
    ("armadillo", &[("armadillo_state", Enum(&["unrolled", "rolled_up", "rolled_up_peeking", "rolled_up_relaxing", "rolled_up_unrolling"]))]),
    ("bee", &[("has_nectar", Bool)]),
    ("cat", &[("sound_variant", Enum(CAT_SOUNDS))]),
    ("chicken", &[("climate_variant", Enum(CLIMATES)), ("sound_variant", Enum(CHICKEN_SOUNDS))]),
    (
        "copper_golem",
        &[
            ("chest_interaction", Enum(&["none", "take", "take_fail", "put", "put_fail"])),
            ("has_flower", Bool),
            ("oxidation_level", Enum(&["unoxidized", "exposed", "weathered", "oxidized"])),
        ],
    ),
    ("cow", &[("climate_variant", Enum(CLIMATES)), ("sound_variant", Enum(COW_SOUNDS))]),
    (
        "creaking",
        &[("creaking_state", Enum(&["neutral", "hostile_observed", "hostile_unobserved", "twitching", "crumbling"])), ("creaking_swaying_ticks", Range(0, 6))],
    ),
    ("egg", &[("climate_variant", Enum(CLIMATES))]),
    ("frostbite", &[("is_ranged_mode", Bool)]),
    ("happy_ghast", &[("can_move", Bool)]),
    ("pig", &[("climate_variant", Enum(CLIMATES)), ("sound_variant", Enum(PIG_SOUNDS))]),
    ("sulfur_cube", &[("sulfur_cube_archetype", Enum(ARCHETYPES))]),
    ("wolf", &[("sound_variant", Enum(WOLF_SOUNDS))]),
    ("zombie_nautilus", &[("variant", Enum(&["default", "coral"]))]),
];

const ARCHETYPES: &[&str] = &[
    "none", "bouncy", "regular", "slow_bouncy", "slow_flat", "fast_flat", "light", "fast_sliding",
    "slow_sliding", "sticky", "high_resistance", "explosive", "hot", "cold",
];
const CAT_SOUNDS: &[&str] = &["default", "royal"];
const CHICKEN_SOUNDS: &[&str] = &["default", "picky"];
const COW_SOUNDS: &[&str] = &["default", "moody"];
const PIG_SOUNDS: &[&str] = &["default", "big", "mini"];
/// Java's "angry" wolf is "mad" here.
const WOLF_SOUNDS: &[&str] = &["default", "big", "cute", "grumpy", "mad", "puglin", "sad"];

/// The bodies of SyncActorProperty, one for each entity type with properties.
pub fn definitions() -> impl Iterator<Item = Compound> {
    DEFINITIONS.iter().map(|(entity, props)| {
        let props = props
            .iter()
            .map(|(name, kind)| {
                let mut c = Compound::new();
                c.insert("name", Tag::String(format!("minecraft:{name}")));
                match kind {
                    Range(min, max) => {
                        c.insert("type", Tag::Int(0));
                        c.insert("min", Tag::Int(*min));
                        c.insert("max", Tag::Int(*max));
                    }
                    Bool => c.insert("type", Tag::Int(2)),
                    Enum(values) => {
                        c.insert("type", Tag::Int(3));
                        c.insert("enum", Tag::List(8, values.iter().map(|v| Tag::String(v.to_string())).collect()));
                    }
                }
                Tag::Compound(c)
            })
            .collect();
        let mut c = Compound::new();
        c.insert("properties", Tag::List(10, props));
        c.insert("type", Tag::String(format!("minecraft:{entity}")));
        c
    })
}

/// A Java variant's place in the Bedrock list; the ones Bedrock names differently
/// ("classic") are its first.
fn variant(registry: &str, id: i32, names: &[&str]) -> i32 {
    let name = match variant_name(registry, id) {
        Some("angry") => "mad",
        n => n.unwrap_or(""),
    };
    names.iter().position(|n| *n == name).unwrap_or(0) as i32
}

/// What a sulfur cube with this item inside is (0 for an empty one).
fn archetype(item: u16) -> i32 {
    let Some(a) = crate::game::mob::kinds::sulfur_cube::archetype(item).filter(|_| item != 0) else { return 0 };
    ARCHETYPES.iter().position(|n| *n == a.name).unwrap_or(0) as i32
}

/// The values of a mob's properties, in the order of their definition.
fn values(d: &Synced) -> Vec<i32> {
    let climate = |registry, i| {
        let own = variant_name(registry, d.get(i).as_int()).and_then(|name| crate::plugin::coats::of(registry, name));
        own.map_or_else(|| variant(registry, d.get(i).as_int(), CLIMATES), |coat| coat.climate)
    };
    let sound = |registry, i, names| variant(registry, d.get(i).as_int(), names);
    match d.ty {
        // Java's idle, rolling, scared (peeking out, or not) and unrolling.
        ty::ARMADILLO => {
            let peeks = if d.charge != 0 { 2 } else { 1 };
            vec![[0, 1, peeks, 4][d.get(m::ARMADILLO_ARMADILLO_STATE).as_int().clamp(0, 3) as usize]]
        }
        ty::BEE => vec![(d.get(m::BEE_FLAGS).as_byte() & crate::game::mob::kinds::bee::FLAG_NECTAR != 0) as i32],
        ty::CAT => vec![sound("cat_sound_variant", m::CAT_SOUND_VARIANT, CAT_SOUNDS)],
        ty::CHICKEN => vec![climate("chicken_variant", m::CHICKEN_VARIANT), sound("chicken_sound_variant", m::CHICKEN_SOUND_VARIANT, CHICKEN_SOUNDS)],
        ty::COPPER_GOLEM => {
            vec![d.get(m::COPPER_GOLEM_COPPER_GOLEM_STATE).as_int().clamp(0, 4), d.saddled as i32, d.get(m::COPPER_GOLEM_WEATHER_STATE).as_int().clamp(0, 3)]
        }
        ty::COW => vec![climate("cow_variant", m::COW_VARIANT), sound("cow_sound_variant", m::COW_SOUND_VARIANT, COW_SOUNDS)],
        ty::CREAKING => {
            use crate::game::mob::kinds::creaking::CRUMBLES;
            let state = if d.get(m::CREAKING_IS_TEARING_DOWN).as_bool() {
                if d.lifetime == CRUMBLES { 4 } else { 3 }
            } else if !d.get(m::CREAKING_IS_ACTIVE).as_bool() {
                0
            } else if d.get(m::CREAKING_CAN_MOVE).as_bool() {
                2
            } else {
                1
            };
            vec![state, if d.lifetime < CRUMBLES { d.lifetime } else { 0 }]
        }
        // Which chicken laid it.
        ty::EGG => vec![match d.get(m::THROWABLE_ITEM_PROJECTILE_ITEM_STACK) {
            Value::Item(s) if s.id == items::item_id("brown_egg").unwrap_or(0) => 1,
            Value::Item(s) if s.id == items::item_id("blue_egg").unwrap_or(0) => 2,
            _ => 0,
        }],
        // Throwing ice balls rather than hitting.
        ty::FROSTBITE => vec![d.ranged as i32],
        ty::HAPPY_GHAST => vec![!d.get(m::HAPPY_GHAST_STAYS_STILL).as_bool() as i32],
        ty::PIG => vec![climate("pig_variant", m::PIG_VARIANT), sound("pig_sound_variant", m::PIG_SOUND_VARIANT, PIG_SOUNDS)],
        ty::SULFUR_CUBE => vec![archetype(d.swallowed)],
        ty::WOLF => vec![sound("wolf_sound_variant", m::WOLF_SOUND_VARIANT, WOLF_SOUNDS)],
        ty::ZOMBIE_NAUTILUS => vec![(variant_name("zombie_nautilus_variant", d.get(m::ZOMBIE_NAUTILUS_VARIANT).as_int()) == Some("warm")) as i32],
        _ => Vec::new(),
    }
}

/// The properties part of AddActor and SetActorData.
pub fn write(b: &mut Vec<u8>, d: &Synced) {
    if let Some(s) = &d.shape {
        // One with a shape of its own is of another type.
        let sleeps = || s.own.shape.as_ref()?.sleeps().filter(|_| super::mobs::in_bed(d).is_some());
        return crate::plugin::shapes::write_properties(b, sleeps().unwrap_or(s.plays), s.walks);
    }
    let v = values(d);
    b.uvar(v.len() as u32);
    for (i, v) in v.into_iter().enumerate() {
        b.uvar(i as u32);
        b.zz32(v);
    }
    b.uvar(0); // no numbers with a fraction
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::mob::types;

    #[test]
    fn values_match_their_definitions() {
        for (name, props) in DEFINITIONS {
            let v = values(&Synced::new(types::by_name(name).unwrap()));
            assert_eq!(v.len(), props.len(), "{name}");
        }
        assert_eq!(definitions().count(), 14);
        let mut b = Vec::new();
        write(&mut b, &Synced::new(ty::SQUID));
        assert_eq!(b, [0, 0]);
        let mut wolf = crate::game::mob::data::Data::new(ty::WOLF);
        wolf.set_int(m::WOLF_SOUND_VARIANT, crate::game::mob::kinds::animal::variant_id("wolf_sound_variant", "angry").unwrap());
        assert_eq!(values(&wolf.snapshot()), [4]);
    }
}
