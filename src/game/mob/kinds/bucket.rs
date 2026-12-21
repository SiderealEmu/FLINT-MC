//! `Bucketable`: mobs a water bucket catches (fish, axolotls, tadpoles). The bucket keeps
//! what the mob was like; `sim/buckets.rs` lets it out again.

use super::animal::ItemRef;
use super::{Interact, own_sound};
use crate::game::ItemStack;
use crate::game::mob::scene::Ent;
use crate::game::mob::{Cx, Mob, leash};
use crate::nbt::{Compound, Tag};

static WATER_BUCKET: ItemRef = ItemRef::new("water_bucket");

/// `Bucketable.bucketMobPickup`: a water bucket used on the mob catches it. None: the click
/// means something else.
pub fn pickup(m: &mut Mob, cx: &mut Cx, _player: &Ent, item: &ItemStack) -> Option<Interact> {
    if !WATER_BUCKET.is(item.id) || !m.alive() || m.removed {
        return None;
    }
    if !m.silent {
        let (java, bedrock) = m.b.bucket_sound(m);
        cx.push(own_sound(m, java, bedrock, 1.0, 1.0));
    }
    let bucket = full_bucket(m)?;
    leash::drop(m, cx, true);
    m.removed = true;
    Some(Interact::Catch(bucket))
}

/// `getBucketItemStack` and `saveToBucketTag`: the bucket with this mob in it.
pub fn full_bucket(m: &Mob) -> Option<ItemStack> {
    let id = crate::data::items::item_id(&format!("{}_bucket", m.t.name))?;
    let mut bucket = ItemStack::new(id, 1);
    let mut tag = Compound::new();
    // `Bucketable.saveDefaultDataToBucketTag`.
    if let Some(name) = &m.custom_name {
        bucket.set_component("custom_name", (**name).clone());
    }
    for (key, on) in [
        ("NoAI", m.no_ai),
        ("Silent", m.silent),
        ("NoGravity", m.no_gravity),
        ("Glowing", m.glowing),
        ("Invulnerable", m.invulnerable),
        ("PersistenceRequired", m.persistent),
    ] {
        if on {
            tag.insert(key, Tag::Byte(1));
        }
    }
    tag.insert("Health", Tag::Float(m.health));
    m.b.save_to_bucket(m, &mut bucket, &mut tag);
    bucket.set_component("bucket_entity_data", Tag::Compound(tag));
    Some(bucket)
}

/// A mob just made comes out of this bucket: the item's components
/// (`Entity.applyComponentsFromItemStack`), then `loadFromBucketTag`.
pub fn pour_out(m: &mut Mob, bucket: &ItemStack) {
    let b = m.b;
    if let Some(name) = bucket.component("custom_name") {
        m.set_custom_name(Some(std::sync::Arc::new(name.clone())));
    }
    if let Some(c) = &bucket.components {
        for (key, value) in &c.0 {
            if let Some(name) = key.strip_prefix("minecraft:") {
                b.apply_component(m, name, value);
            }
        }
    }
    let empty = Compound::new();
    let tag = bucket.component("bucket_entity_data").and_then(|t| t.as_compound()).unwrap_or(&empty);
    // `Bucketable.loadDefaultDataFromBucketTag`.
    let flag = |key: &str| tag.int(key).map(|v| v != 0);
    if let Some(v) = flag("NoAI") {
        m.set_no_ai(v);
    }
    if let Some(v) = flag("Silent") {
        m.set_silent(v);
    }
    if let Some(v) = flag("NoGravity") {
        m.set_no_gravity(v);
    }
    if let Some(v) = flag("Glowing") {
        m.glowing = v;
        m.refresh_look();
    }
    if let Some(v) = flag("Invulnerable") {
        m.invulnerable = v;
    }
    if flag("PersistenceRequired") == Some(true) {
        m.persistent = true;
    }
    if let Some(h) = tag.get("Health").and_then(|t| t.as_f64()) {
        m.set_health(h as f32);
    }
    b.load_from_bucket(m, tag);
    b.set_from_bucket(m, true);
}
