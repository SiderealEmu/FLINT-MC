//! The values entities start with that are not zero (`defineSynchedData`). Clients start with the same,
//! so nobody is told of them until they change.

use super::MobType;
use super::data::{Data, Value};
use super::kinds::animal::variant_id;
use super::types_gen::{base, id, meta};

/// Kinds whose look is an entry of a registry: (type, value, registry, the entry they start with).
const VARIANTS: &[(u16, u8, &str, &str)] = &[
    (id::COW, meta::COW_VARIANT, "cow_variant", "temperate"),
    (id::COW, meta::COW_SOUND_VARIANT, "cow_sound_variant", "classic"),
    (id::PIG, meta::PIG_VARIANT, "pig_variant", "temperate"),
    (id::PIG, meta::PIG_SOUND_VARIANT, "pig_sound_variant", "classic"),
    (id::CHICKEN, meta::CHICKEN_VARIANT, "chicken_variant", "temperate"),
    (id::CHICKEN, meta::CHICKEN_SOUND_VARIANT, "chicken_sound_variant", "classic"),
    (id::CAT, meta::CAT_VARIANT, "cat_variant", "black"),
    (id::CAT, meta::CAT_SOUND_VARIANT, "cat_sound_variant", "classic"),
    (id::WOLF, meta::WOLF_VARIANT, "wolf_variant", "pale"),
    (id::WOLF, meta::WOLF_SOUND_VARIANT, "wolf_sound_variant", "classic"),
    (id::FROG, meta::FROG_VARIANT, "frog_variant", "temperate"),
    (id::ZOMBIE_NAUTILUS, meta::ZOMBIE_NAUTILUS_VARIANT, "zombie_nautilus_variant", "temperate"),
];

pub fn define(d: &mut Data, t: &MobType, ty: u16) {
    if t.has(MobType::LIVING) {
        d.define(meta::LIVING_ENTITY_HEALTH, Value::Float(1.0));
    }
    if t.is_a(base::ABSTRACTCUBEMOB) {
        d.define(meta::ABSTRACT_CUBE_MOB_ID_SIZE, Value::Int(1));
    }
    if t.is_a(base::HANGINGENTITY) {
        d.define(meta::HANGING_ENTITY_DIRECTION, Value::Int(3)); // south
    }
    for (_, value, registry, name) in VARIANTS.iter().filter(|v| v.0 == ty) {
        // (The first there is, where a pack has none of that name.)
        d.define(*value, Value::Int(variant_id(registry, name).unwrap_or(0)));
    }
    match ty {
        id::ALLAY => d.define(meta::ALLAY_CAN_DUPLICATE, Value::Bool(true)),
        // (`DEFAULT_DIRECTION` is south.)
        id::ITEM_FRAME | id::GLOW_ITEM_FRAME | id::PAINTING => d.define(meta::HANGING_ENTITY_DIRECTION, Value::Int(3)),
        id::ARMOR_STAND => super::decor::stand::POSES.iter().for_each(|(_, id, pose)| d.define(*id, Value::Rotations(*pose))),
        id::ARROW => d.define(meta::ARROW_ID_EFFECT_COLOR, Value::Int(-1)),
        id::BEE => d.define(meta::BEE_ANGER_END_TIME, Value::Long(-1)),
        id::CAT => d.define(meta::CAT_COLLAR_COLOR, Value::Int(14)),
        id::CREAKING => d.define(meta::CREAKING_CAN_MOVE, Value::Bool(true)),
        id::CREEPER => d.define(meta::CREEPER_SWELL_DIR, Value::Int(-1)),
        id::DOLPHIN => d.define(meta::DOLPHIN_MOISTNESS_LEVEL, Value::Int(2400)),
        id::ENDER_DRAGON => d.define(meta::ENDER_DRAGON_PHASE, Value::Int(10)),
        id::GOAT => [meta::GOAT_HAS_LEFT_HORN, meta::GOAT_HAS_RIGHT_HORN].into_iter().for_each(|v| d.define(v, Value::Bool(true))),
        id::SALMON => d.define(meta::SALMON_TYPE, Value::Int(1)),
        id::SHULKER => d.define(meta::SHULKER_COLOR, Value::Byte(16)),
        id::SNOW_GOLEM => d.define(meta::SNOW_GOLEM_PUMPKIN, Value::Byte(16)),
        id::SULFUR_CUBE => d.define(meta::SULFUR_CUBE_MAX_FUSE, Value::Int(-1)),
        id::WOLF => {
            d.define(meta::WOLF_COLLAR_COLOR, Value::Int(14));
            d.define(meta::WOLF_ANGER_END_TIME, Value::Long(-1));
        }
        _ => {}
    }
}
