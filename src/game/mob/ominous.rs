//! Ominous item spawners (vanilla `OminousItemSpawner`): the swirl an ominous trial
//! spawner hangs above a player or one of its mobs, which a few seconds later lets an item
//! fall or shoots it down. This is the entity's state, synched item and save format; the
//! sim ticks it (`sim/trial.rs` `item_spawner_tick`), because shooting uses the dispenser's
//! projectile code.

use super::data::Value;
use super::kinds::{Behavior, Kind};
use super::types_gen::{id, meta};
use super::{Cx, Damage, Mob, SpawnReason};
use crate::game::ItemStack;
use crate::nbt::{Compound, Tag};

/// `TICKS_BEFORE_ABOUT_TO_SPAWN_SOUND`.
pub const WARNING_TICKS: i64 = 36;

pub struct ItemSpawnerBehavior;
pub static ITEM_SPAWNER: ItemSpawnerBehavior = ItemSpawnerBehavior;

/// `OminousItemSpawner.create`: one that lets `item` go after `after` ticks (60 to 120).
pub fn create(pos: [f64; 3], item: ItemStack, after: i64) -> Mob {
    let mut m = Mob::new(id::OMINOUS_ITEM_SPAWNER, 0, pos, SpawnReason::Triggered);
    m.kind = Kind::ItemSpawner { after };
    set_item(&mut m, item);
    m
}

pub fn item(m: &Mob) -> ItemStack {
    match m.data.get(meta::OMINOUS_ITEM_SPAWNER_ITEM) {
        Value::Item(s) => s.clone(),
        _ => ItemStack::EMPTY,
    }
}

pub fn set_item(m: &mut Mob, item: ItemStack) {
    m.data.set(meta::OMINOUS_ITEM_SPAWNER_ITEM, Value::Item(item));
}

/// `spawnItemAfterTicks`: the tick of its life at which the item goes.
pub fn after(m: &Mob) -> i64 {
    match m.kind {
        Kind::ItemSpawner { after } => after,
        _ => 0,
    }
}

impl Behavior for ItemSpawnerBehavior {
    fn create(&self, m: &mut Mob) {
        m.kind = Kind::ItemSpawner { after: 0 };
        m.no_physics = true;
        m.solid = false;
        set_item(m, ItemStack::EMPTY);
    }

    fn pushable(&self, _m: &Mob) -> bool {
        false
    }

    /// `hurtServer`: nothing hurts it (`/kill` removes it all the same).
    fn hurt_non_living(&self, _m: &mut Mob, _cx: &mut Cx, _d: Damage, _amount: f32) -> bool {
        false
    }

    fn save(&self, m: &Mob, c: &mut Compound) {
        let item = item(m);
        if !item.is_empty() {
            c.insert("item", Tag::Compound(item.to_nbt()));
        }
        c.insert("spawn_item_after_ticks", Tag::Long(after(m)));
    }

    fn load(&self, m: &mut Mob, c: &Compound) {
        set_item(m, c.compound("item").map_or(ItemStack::EMPTY, ItemStack::from_nbt));
        m.kind = Kind::ItemSpawner { after: c.long("spawn_item_after_ticks").unwrap_or(0) };
    }
}
