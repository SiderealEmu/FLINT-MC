//! What the effects in an enchantment's file have to look like (`EnchantmentEffectComponents`).
//! What they do: `enchant_fx`.

use super::codec::{self, C, C::*, D, F, F::*, Read, doubles, list_of, read, read_fields};
use super::component_format::{FLOATS, OPERATIONS, POS, SOUND};
use super::env_format::PARTICLE;
use super::land_format::{BLOCK_TEST, PROVIDER, floats_within};
use super::loot_format::A_CONDITION;
use super::{loot_context, predicate};
use crate::command::snbt::java_float;
use crate::nbt::{Compound, Tag};

/// `EnchantmentEffectComponents.CODEC`.
pub(super) const EFFECTS: C = C::Own(|t| {
    let key = |k: &str| read(&Named("enchantment_effect_component_type"), &Tag::String(k.into())).map(|t| t.as_str().unwrap_or_default().to_string());
    codec::map(t, key, |k, v| effect(k.trim_start_matches("minecraft:"), v), true, str::to_string)
});

/// The kinds of effects (`EnchantmentEffectComponents`).
pub const KINDS: [&str; 31] = [
    "ammo_use", "armor_effectiveness", "attributes", "block_experience", "crossbow_charge_time", "crossbow_charging_sounds", "damage", "damage_immunity",
    "damage_protection", "equipment_drops", "fishing_luck_bonus", "fishing_time_reduction", "hit_block", "item_damage", "knockback", "location_changed",
    "mob_experience", "post_attack", "post_piercing_attack", "prevent_armor_change", "prevent_equipment_drop", "projectile_count", "projectile_piercing",
    "projectile_spawned", "projectile_spread", "repair_with_xp", "smash_damage_per_fallen_block", "tick", "trident_return_acceleration", "trident_sound",
    "trident_spin_attack_strength",
];

/// What the effects on entities do (`EnchantmentEntityEffect`).
pub const ACTS: [&str; 15] = [
    "all_of", "apply_exhaustion", "apply_impulse", "apply_mob_effect", "change_item_damage", "damage_entity", "explode", "ignite", "play_sound", "replace_block",
    "replace_disk", "run_function", "set_block_properties", "spawn_particles", "summon_entity",
];

const WHEN: F = May("requirements", A_CONDITION);
const SIDE: C = Enum(&["attacker", "damaging_entity", "victim"]);

/// One of an enchantment's effects.
fn effect(kind: &str, v: &Tag) -> Read {
    let (format, place) = match kind {
        "damage_immunity" => (&Rec(&[Must("effect", Unit), WHEN]), "enchanted_damage"),
        "post_attack" => (&Rec(&[Must("enchanted", SIDE), Must("affected", SIDE), Must("effect", TO_ENTITY), WHEN]), "enchanted_damage"),
        "post_piercing_attack" => (&ON_ENTITY, "enchanted_damage"),
        "equipment_drops" => (&Rec(&[Must("enchanted", Enum(&["attacker", "victim"])), Must("effect", VALUE), WHEN]), "enchanted_damage"),
        "hit_block" => (&ON_ENTITY, "hit_block"),
        "projectile_spawned" | "tick" => (&ON_ENTITY, "enchanted_entity"),
        "location_changed" => (&Rec(&[Must("effect", AT_PLACE), WHEN]), "enchanted_location"),
        "attributes" => return read(&List(&Rec(ATTRIBUTE)), v),
        "crossbow_charge_time" | "trident_spin_attack_strength" => return read(&VALUE, v),
        "crossbow_charging_sounds" => return read(&List(&Rec(&[May("start", SOUND), May("mid", SOUND), May("end", SOUND)])), v),
        "trident_sound" => return read(&List(&SOUND), v),
        "prevent_equipment_drop" | "prevent_armor_change" => return read(&Unit, v),
        "damage_protection" | "damage" | "smash_damage_per_fallen_block" | "knockback" | "armor_effectiveness" => (&ON_VALUE, "enchanted_damage"),
        "item_damage" | "ammo_use" | "projectile_piercing" | "block_experience" | "repair_with_xp" => (&ON_VALUE, "enchanted_item"),
        _ => (&ON_VALUE, "enchanted_entity"),
    };
    read(&List(format), v).then(|list| {
        // `Validatable.listValidatorForContext`.
        let place = loot_context::id(place).unwrap_or_default();
        let wrong = list.as_list().into_iter().flatten().enumerate().find_map(|(i, e)| {
            let when = e.as_compound()?.get("requirements")?;
            Some((i, loot_context::check("predicate", &predicate::tag_json(when), place).err()?))
        });
        wrong.map_or(Read::ok(list), |(i, e)| Read::fail(format!("Validation error:  at [{i}].requirements: [Error] {e}")))
    })
}

/// `ConditionalEffect`.
const ON_VALUE: C = Rec(&[Must("effect", VALUE), WHEN]);
const ON_ENTITY: C = Rec(&[Must("effect", TO_ENTITY), WHEN]);

/// `LevelBasedValue.CODEC`.
const LEVEL: C = C::Own(|t| {
    const TYPED: C = By("type", &Named("enchantment_level_based_value_type"), |kind| match kind {
        "clamped" => &[F::Own(clamped)],
        "exponent" => &[Must("base", LEVEL), Must("power", LEVEL)],
        "fraction" => &[Must("numerator", LEVEL), Must("denominator", LEVEL)],
        "levels_squared" => &[Must("added", Float)],
        "linear" => &[Must("base", Float), Must("per_level_above_first", Float)],
        _ => &[Must("values", List(&Float)), Must("fallback", LEVEL)],
    });
    read(&Either(&Float, &TYPED), t)
});

fn clamped(c: &Compound) -> Read<Compound> {
    read_fields(&[Must("value", LEVEL), Must("min", Float), Must("max", Float)], c).then(|c| {
        let [min, max] = ["min", "max"].map(|k| c.float(k).unwrap_or_default() as f32);
        let shown = |v: f32| java_float(v as f64, true);
        if max <= min { Read::fail(format!("Max must be larger than min, min: {}, max: {}", shown(min), shown(max))) } else { Read::ok(c) }
    })
}

/// `EnchantmentValueEffect.CODEC`.
const VALUE: C = C::Own(|t| {
    const TYPED: C = By("type", &Named("enchantment_value_effect_type"), |kind| match kind {
        "add" | "set" => &[Must("value", LEVEL)],
        "all_of" => &[Must("effects", List(&VALUE))],
        "multiply" => &[Must("factor", LEVEL)],
        "remove_binomial" => &[Must("chance", LEVEL)],
        _ => &[Must("base", LEVEL), Must("exponent", LEVEL)],
    });
    read(&TYPED, t)
});

/// `EnchantmentEntityEffect.CODEC`.
const TO_ENTITY: C = C::Own(|t| {
    const TYPED: C = By("type", &Named("enchantment_entity_effect_type"), |kind| if kind == "all_of" { &[Must("effects", List(&TO_ENTITY))] } else { act(kind) });
    read(&TYPED, t)
});

/// `EnchantmentLocationBasedEffect.CODEC`, and a list of them with their conditions.
pub(super) const AT_PLACES: C = List(&Rec(&[Must("effect", AT_PLACE), WHEN]));
const AT_PLACE: C = C::Own(|t| {
    const TYPED: C = By("type", &Named("enchantment_location_based_effect_type"), |kind| match kind {
        "all_of" => &[Must("effects", List(&AT_PLACE))],
        "attribute" => ATTRIBUTE,
        kind => act(kind),
    });
    read(&TYPED, t)
});

const ATTRIBUTE: &[F] = &[Must("id", Id), Must("attribute", Named("attribute")), Must("amount", LEVEL), Must("operation", Enum(&OPERATIONS))];
const PLACE: C = C::Own(|t| doubles(t, 3).map(|v| list_of(v.into_iter().map(Tag::Double).collect())));
const BY: F = Or("offset", POS, D::Nothing);
const TOLD: F = May("trigger_game_event", Reg("game_event"));

/// What the effects on entities and at places have in common.
fn act(kind: &str) -> &'static [F] {
    match kind {
        "apply_mob_effect" => {
            &[Must("to_apply", Set("mob_effect")), Must("min_duration", LEVEL), Must("max_duration", LEVEL), Must("min_amplifier", LEVEL), Must("max_amplifier", LEVEL)]
        }
        "change_item_damage" | "apply_exhaustion" => &[Must("amount", LEVEL)],
        "damage_entity" => &[Must("min_damage", LEVEL), Must("max_damage", LEVEL), Must("damage_type", Reg("damage_type"))],
        "explode" => &[
            May("attribute_to_user", Bool),
            May("damage_type", Reg("damage_type")),
            May("knockback_multiplier", LEVEL),
            May("immune_blocks", Set("block")),
            May("offset", PLACE),
            Must("radius", LEVEL),
            May("create_fire", Bool),
            Must("block_interaction", Enum(&["none", "block", "mob", "tnt", "trigger"])),
            May("small_particle", PARTICLE),
            May("large_particle", PARTICLE),
            May("block_particles", List(&Rec(&[Must("particle", PARTICLE), May("scaling", Float), May("speed", Float), Must("weight", NotNegative)]))),
            May("sound", SOUND),
        ],
        "ignite" => &[Must("duration", LEVEL)],
        "apply_impulse" => &[Must("direction", PLACE), Must("coordinate_scale", PLACE), Must("magnitude", LEVEL)],
        "play_sound" => &[
            Must("sound", Compact(&ListOf(&SOUND, 0, 255), &SOUND)),
            Must("volume", Then(&FLOATS, |t| floats_within(t, 1.0e-5, 10.0))),
            Must("pitch", Then(&FLOATS, |t| floats_within(t, 1.0e-5, 2.0))),
        ],
        "replace_block" => &[BY, May("predicate", BLOCK_TEST), Must("block_state", PROVIDER), TOLD],
        "replace_disk" => &[Must("radius", LEVEL), Must("height", LEVEL), BY, May("predicate", BLOCK_TEST), Must("block_state", PROVIDER), TOLD],
        "run_function" => &[Must("function", Id)],
        "set_block_properties" => &[Must("properties", Map(&Str, &Str)), BY, TOLD],
        "spawn_particles" => &[
            Must("particle", PARTICLE),
            Must("horizontal_position", WHERE),
            Must("vertical_position", WHERE),
            Must("horizontal_velocity", SPEED),
            Must("vertical_velocity", SPEED),
            May("speed", FLOATS),
        ],
        _ => &[Must("entity", Set("entity_type")), May("join_team", Bool)],
    }
}

const SPEED: C = Rec(&[May("movement_scale", Float), May("base", FLOATS)]);

/// `SpawnParticlesEffect.PositionSource`.
const WHERE: C = Then(&Rec(&[Must("type", Enum(&["entity_position", "in_bounding_box"])), May("offset", Float), May("scale", PositiveF)]), |t| {
    let c = t.as_compound();
    let scaled = c.and_then(|c| c.float("scale")).is_some_and(|v| v != 1.0);
    if scaled && c.and_then(|c| c.str("type")) == Some("entity_position") { Read::fail("Cannot scale an entity position coordinate source") } else { Read::ok(t) }
});

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn told(v: Value) -> String {
        codec::of_json(|| read(&EFFECTS, &predicate::json_tag(&v))).result().err().unwrap_or_default()
    }

    #[test]
    fn vanillas_enchantments_pass() {
        let mut n = 0;
        for path in crate::data::items::datapack_list("enchantment/") {
            let v = crate::data::items::datapack_json(path).unwrap();
            assert_eq!(v.get("effects").map(|v| told(v.clone())).unwrap_or_default(), "", "{path}");
            n += 1;
        }
        assert!(n > 40, "{n}");
    }

    /// As vanilla's log says of packs made for older versions (Dec 2026, 26.4.1).
    #[test]
    fn mistakes_are_told_in_vanillas_words() {
        let damage = |requirements: Value, value: Value| json!({"minecraft:damage": [{"effect": {"type": "add", "value": value}, "requirements": requirements}]});
        assert_eq!(told(damage(json!({"type": "entity_properties", "entity": "this"}), json!(1))), "");
        let old = json!({"condition": "minecraft:random_chance", "chance": 1});
        assert_eq!(told(damage(old.clone(), json!(1))), format!("No key type in MapLike[{old}] missed input: {}", damage(old.clone(), json!(1))));
        let clamped = json!({"type": "clamped", "value": 1, "min": 2, "max": 1});
        assert!(told(json!({"crossbow_charge_time": {"type": "add", "value": clamped}})).contains("; Second: Max must be larger than min, min: 2.0, max: 1.0 missed input: "));
        let score = json!({"type": "int_value_check", "value": {"type": "score", "target": "attacker", "score": "x"}, "test": 1});
        assert_eq!(told(damage(score.clone(), json!(1))), "");
        let tick = json!({"tick": [{"effect": {"type": "ignite", "duration": 1}, "requirements": score}]});
        assert!(told(tick).starts_with("Validation error:  at [0].requirements: [Error] Parameters [<parameter minecraft:attacking_entity>] are not provided in this context missed input: "));
        let none = "Unknown registry key in ResourceKey[minecraft:root / minecraft:enchantment_effect_component_type]: minecraft:none";
        assert!(told(json!({"none": {}})).starts_with(&format!("{none}; {none} missed input: ")));
    }
}
