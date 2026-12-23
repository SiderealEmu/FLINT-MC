//! Vehicles that are not living: boats and minecarts. This file holds what vanilla's
//! `VehicleEntity` and `ContainerEntity` give them all: the wobble when hit, breaking into
//! an item, and a chest's worth of slots that spill when the vehicle goes.

pub mod boat;
pub mod minecart;
pub mod cart_track;

use super::scene::Ent;
use super::types_gen::meta;
use super::{Action, Cx, Damage, Mob};
use crate::game::ItemStack;
use crate::game::gameevent::GameEvent;
use crate::nbt::{Compound, Tag};

/// What `hurt` did to a vehicle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hurt {
    /// Invulnerable to this: nothing happened.
    No,
    /// It wobbles.
    Wobble,
    /// It broke: `drop` says whether its item falls out (a creative player's hit only
    /// removes it).
    Broke { drop: bool },
}

/// `VehicleEntity.hurtServer`: each hit adds ten times its damage to the vehicle's damage
/// value, which drains by one a tick; past 40 (or at once for a creative player, or when the
/// type says the source destroys it) the vehicle breaks. The caller removes it.
pub fn hurt(m: &mut Mob, cx: &mut Cx, d: &Damage, amount: f32, source_destroys: bool) -> Hurt {
    if m.removed {
        return Hurt::Wobble;
    }
    let creative = d.attacker.and_then(|a| cx.scene.get(a)).is_some_and(|e| e.player && e.has(Ent::CREATIVE));
    // isInvulnerableToBase
    if (m.is_invulnerable() && !d.kind.bypasses_invulnerability() && !creative)
        || (d.kind.is_fire() && m.t.has(super::MobType::FIRE_IMMUNE))
        || (d.kind.is_fall() && m.tagged("fall_damage_immune"))
    {
        return Hurt::No;
    }
    let dir = m.data.int(meta::VEHICLE_ENTITY_ID_HURTDIR);
    m.data.set_int(meta::VEHICLE_ENTITY_ID_HURTDIR, -dir);
    m.data.set_int(meta::VEHICLE_ENTITY_ID_HURT, 10);
    // markHurt: viewers get the velocity again.
    m.tracker.sync_velocity = true;
    let damage = m.data.float(meta::VEHICLE_ENTITY_ID_DAMAGE) + amount * 10.0;
    m.data.set_float(meta::VEHICLE_ENTITY_ID_DAMAGE, damage);
    heard(m, cx, GameEvent::EntityDamage, d.attacker);
    if (creative || !(damage > 40.0)) && !source_destroys {
        if creative { Hurt::Broke { drop: false } } else { Hurt::Wobble }
    } else {
        Hurt::Broke { drop: true }
    }
}

/// What Bedrock shows of a boat or minecart that is not Java data (`Synced.moving`,
/// `on_rails` and `fuse`), once a tick.
pub fn bedrock_extras(m: &mut Mob) {
    m.data.set_moving(m.pos != m.tracker.last);
    m.tracker.last = m.pos;
    if let super::kinds::Kind::Minecart(c) = &m.kind {
        let fuse = if let minecart::Cargo::Tnt { fuse, .. } = c.cargo { fuse } else { -1 };
        m.data.set_cart(c.on_rails, fuse);
    }
}

/// What a boat or minecart starts with besides zeros (`VehicleEntity.defineSynchedData`): the
/// side it rocks to when hit is 1 or -1.
pub fn define_data(m: &mut Mob) {
    m.data.define(meta::VEHICLE_ENTITY_ID_HURTDIR, super::data::Value::Int(1));
}

/// What a boat or minecart does not save goes on as it was when `/data merge` gives it other
/// cargo. (`save::carry_on` sees to the rest.)
pub fn carry_over(old: &Mob, new: &mut Mob) {
    match (&old.kind, &mut new.kind) {
        (super::kinds::Kind::Boat(o), super::kinds::Kind::Boat(n)) => {
            let chest = n.chest.take();
            *n = o.clone();
            n.chest = chest;
        }
        (super::kinds::Kind::Minecart(o), super::kinds::Kind::Minecart(n)) => {
            (n.on_rails, n.experimental, n.threw) = (o.on_rails, o.experimental, o.threw);
            n.steps.clone_from(&o.steps);
        }
        _ => {}
    }
}

/// The wobble fades: `hurtTime` and `damage` count down each tick (the start of a boat's
/// and a minecart's `tick`).
pub fn tick_hurt(m: &mut Mob) {
    let t = m.data.int(meta::VEHICLE_ENTITY_ID_HURT);
    if t > 0 {
        m.data.set_int(meta::VEHICLE_ENTITY_ID_HURT, t - 1);
    }
    let d = m.data.float(meta::VEHICLE_ENTITY_ID_DAMAGE);
    if d > 0.0 {
        m.data.set_float(meta::VEHICLE_ENTITY_ID_DAMAGE, d - 1.0);
    }
}

/// Sculk hears `event` at the vehicle, as something that `by` did (`Entity.gameEvent`).
pub fn heard(m: &Mob, cx: &mut Cx, event: GameEvent, by: Option<i32>) {
    cx.push(Action::GameEvent { event, pos: m.pos, by, state: None });
}

/// `VehicleEntity.destroy(level, dropItem)`: the vehicle's item falls where it was, keeping
/// a custom name, when the `entity_drops` rule allows.
pub fn drop_item(m: &Mob, cx: &mut Cx, item: &str) {
    if !cx.entity_drops {
        return;
    }
    let Some(id) = crate::data::items::item_id(item) else { return };
    let mut stack = ItemStack::new(id, 1);
    if let Some(name) = &m.custom_name {
        stack.set_component("custom_name", (**name).clone());
    }
    cx.push(Action::DropItem { pos: m.pos, stack, vel: None });
}

/// The end of `chestVehicleDestroyed`: a player who breaks a chest vehicle by hand (not with
/// an arrow) angers the piglins around them that see it, when the `entity_drops` rule
/// lets the chest spill.
pub fn anger_piglins(cx: &mut Cx, d: &Damage) {
    if !cx.entity_drops {
        return;
    }
    if let Some(player) = d.direct.and_then(|id| cx.scene.get(id)).filter(|e| e.player).map(|e| e.id) {
        cx.push(Action::AngerPiglins { player, only_if_seen: true });
    }
}

/// The types of vehicles that have a chest (`chest`).
pub fn with_chests() -> &'static [u16] {
    static OF: std::sync::OnceLock<Vec<u16>> = std::sync::OnceLock::new();
    OF.get_or_init(|| {
        let has = |t: &super::MobType| t.base & (super::types_gen::base::ABSTRACTCHESTBOAT | super::types_gen::base::ABSTRACTMINECARTCONTAINER) != 0;
        super::types_gen::TYPES.iter().enumerate().filter(|(_, t)| has(t)).map(|(i, _)| i as u16).collect()
    })
}

/// A vehicle's chest, if it has one.
pub fn chest(m: &Mob) -> Option<&Chest> {
    match &m.kind {
        super::kinds::Kind::Boat(b) => b.chest.as_deref(),
        super::kinds::Kind::Minecart(c) => match &c.cargo {
            minecart::Cargo::Chest(chest) | minecart::Cargo::Hopper { chest, .. } => Some(chest),
            _ => None,
        },
        _ => None,
    }
}

pub fn chest_mut(m: &mut Mob) -> Option<&mut Chest> {
    match &mut m.kind {
        super::kinds::Kind::Boat(b) => b.chest.as_deref_mut(),
        super::kinds::Kind::Minecart(c) => match &mut c.cargo {
            minecart::Cargo::Chest(chest) | minecart::Cargo::Hopper { chest, .. } => Some(chest),
            _ => None,
        },
        _ => None,
    }
}

/// The slots of a chest boat or a minecart with a chest or hopper (vanilla
/// `ContainerEntity`): items, or a loot table that fills them when first opened.
#[derive(Clone, Debug, Default)]
pub struct Chest {
    pub items: Vec<ItemStack>,
    pub loot_table: Option<String>,
    pub loot_seed: i64,
    /// Bumped on every change, so open screens know to look again.
    pub version: u32,
}

impl Chest {
    pub fn new(size: usize) -> Chest {
        Chest { items: vec![ItemStack::EMPTY; size], loot_table: None, loot_seed: 0, version: 0 }
    }

    /// `addChestVehicleSaveData`.
    pub fn save(&self, c: &mut Compound) {
        if let Some(t) = &self.loot_table {
            c.insert("LootTable", Tag::String(t.clone()));
            if self.loot_seed != 0 {
                c.insert("LootTableSeed", Tag::Long(self.loot_seed));
            }
        } else {
            // ContainerHelper.saveAllItems: only the filled slots, each with its slot number.
            let list: Vec<Tag> = self
                .items
                .iter()
                .enumerate()
                .filter(|(_, s)| !s.is_empty())
                .map(|(i, s)| {
                    let mut e = s.to_nbt();
                    e.insert("Slot", Tag::Byte(i as i8));
                    Tag::Compound(e)
                })
                .collect();
            c.insert("Items", Tag::List(10, list));
        }
    }

    /// `readChestVehicleSaveData`.
    pub fn load(&mut self, c: &Compound) {
        let size = self.items.len();
        self.items = vec![ItemStack::EMPTY; size];
        self.loot_table = c.str("LootTable").and_then(crate::command::reader::valid_id);
        self.loot_seed = c.long("LootTableSeed").unwrap_or(0);
        if self.loot_table.is_none() {
            self.items = crate::game::container::read_items(c.list("Items"), size);
        }
        self.version = self.version.wrapping_add(1);
    }

    /// `chestVehicleRemoved` for a vehicle that was destroyed: the contents scatter around
    /// its block (`Containers.dropContents`).
    pub fn spill(&mut self, m: &Mob, cx: &mut Cx) {
        if !cx.entity_drops {
            return;
        }
        let items: Vec<ItemStack> = self.items.iter_mut().map(std::mem::take).collect();
        self.version = self.version.wrapping_add(1);
        // getChestVehicleItem unpacks the loot table first: a chest that was never opened
        // spills its loot.
        let loot = self.loot_table.take().map(|t| (t, std::mem::take(&mut self.loot_seed)));
        if items.iter().any(|s| !s.is_empty()) || loot.is_some() {
            cx.push(Action::Spill { pos: m.pos, items, loot });
        }
    }
}
