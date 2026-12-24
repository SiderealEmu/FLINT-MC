//! Mob attributes (vanilla `AttributeMap`): base values from the type's defaults plus
//! modifiers (baby speed, effects, equipment, spawn bonuses...), with cached values.

use super::types::MobType;
use super::types_gen::attr::{self, COUNT, INFO};
use std::borrow::Cow;

/// Attributes the Java client keeps in sync (vanilla `Attribute.isClientSyncable`).
pub const SYNCABLE: u64 = {
    let mut m = 0u64;
    let ids = [
        attr::AIR_DRAG_MODIFIER,
        attr::ARMOR,
        attr::ARMOR_TOUGHNESS,
        attr::ATTACK_SPEED,
        attr::BELOW_NAME_DISTANCE,
        attr::BLOCK_BREAK_SPEED,
        attr::BLOCK_INTERACTION_RANGE,
        attr::BOUNCINESS,
        attr::BURNING_TIME,
        attr::CAMERA_DISTANCE,
        attr::EXPLOSION_KNOCKBACK_RESISTANCE,
        attr::ENTITY_INTERACTION_RANGE,
        attr::FALL_DAMAGE_MULTIPLIER,
        attr::FLYING_SPEED,
        attr::FRICTION_MODIFIER,
        attr::GRAVITY,
        attr::JUMP_STRENGTH,
        attr::LUCK,
        attr::MAX_ABSORPTION,
        attr::MAX_HEALTH,
        attr::MINING_EFFICIENCY,
        attr::MOVEMENT_EFFICIENCY,
        attr::MOVEMENT_SPEED,
        attr::NAME_TAG_DISTANCE,
        attr::OXYGEN_BONUS,
        attr::SAFE_FALL_DISTANCE,
        attr::SCALE,
        attr::SNEAKING_SPEED,
        attr::STEP_HEIGHT,
        attr::SUBMERGED_MINING_SPEED,
        attr::SWEEPING_DAMAGE_RATIO,
        attr::WATER_MOVEMENT_EFFICIENCY,
    ];
    let mut i = 0;
    while i < ids.len() {
        m |= 1 << ids[i];
        i += 1;
    }
    m
};

#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Modifier {
    pub attr: u8,
    pub id: Cow<'static, str>,
    pub amount: f64,
    /// 0 add value, 1 add multiplied base, 2 add multiplied total.
    pub op: u8,
    /// Not saved (effects, powder snow, equipment).
    pub transient: bool,
    /// From worn or held items (replaced whenever equipment changes).
    pub from_equipment: bool,
}

#[derive(Debug)]
pub struct Attrs {
    /// NaN where the type leaves the attribute at its default.
    base: [f64; COUNT],
    value: [f64; COUNT],
    mods: Vec<Modifier>,
    /// Attributes whose value changed since the clients were told (bit per id).
    pub changed: u64,
    present: u64,
    /// Attributes that ever had a base or a modifier of their own (`AttributeMap.getInstance`):
    /// those are saved even when they are back at the default.
    touched: u64,
}

crate::clone_fields!(Attrs {
    base, value, mods, changed, present, touched,
});

/// The value of an attribute with this base under the modifiers of it in a list.
pub fn value_of(a: u8, base: f64, mods: &[Modifier]) -> f64 {
    let mut b = base;
    for m in mods.iter().filter(|m| m.attr == a && m.op == 0) {
        b += m.amount;
    }
    let mut v = b;
    for m in mods.iter().filter(|m| m.attr == a && m.op == 1) {
        v += b * m.amount;
    }
    for m in mods.iter().filter(|m| m.attr == a && m.op == 2) {
        v *= 1.0 + m.amount;
    }
    let (_, _, lo, hi) = INFO[a as usize];
    v.clamp(lo, hi)
}

impl Attrs {
    pub fn new(t: &MobType) -> Attrs {
        let mut base = [f64::NAN; COUNT];
        let mut present = 0u64;
        for &(id, v) in t.attrs {
            base[id as usize] = v;
            present |= 1 << id;
        }
        let mut value = [0.0; COUNT];
        for i in 0..COUNT {
            value[i] = if base[i].is_nan() { INFO[i].1 } else { base[i] };
        }
        Attrs { base, value, mods: Vec::new(), changed: 0, present, touched: 0 }
    }

    #[inline]
    pub fn get(&self, a: u8) -> f64 {
        self.value[a as usize]
    }
    #[inline]
    pub fn has(&self, a: u8) -> bool {
        self.present & (1 << a) != 0
    }
    pub fn base(&self, a: u8) -> f64 {
        let b = self.base[a as usize];
        if b.is_nan() { INFO[a as usize].1 } else { b }
    }
    pub fn set_base(&mut self, a: u8, v: f64) {
        self.base[a as usize] = v;
        self.present |= 1 << a;
        self.touched |= 1 << a;
        self.recompute(a);
    }
    /// The attribute was looked at to change it (`AttributeMap.getInstance`): it is saved from now on.
    pub fn touch(&mut self, a: u8) {
        self.touched |= 1 << a;
    }
    pub fn is_touched(&self, a: u8) -> bool {
        self.touched >> a & 1 != 0
    }
    pub fn modifiers(&self) -> &[Modifier] {
        &self.mods
    }
    pub fn modifier(&self, a: u8, id: &str) -> Option<&Modifier> {
        self.mods.iter().find(|m| m.attr == a && m.id == id)
    }
    /// Add or replace a modifier (saved with the mob).
    pub fn set_modifier(&mut self, a: u8, id: impl Into<Cow<'static, str>>, amount: f64, op: u8) {
        self.put(a, id.into(), amount, op, false, false);
    }
    /// Add or replace a modifier that is not saved (effects, powder snow, babies).
    pub fn set_transient(&mut self, a: u8, id: impl Into<Cow<'static, str>>, amount: f64, op: u8) {
        self.put(a, id.into(), amount, op, true, false);
    }
    /// A modifier from equipment (`refresh_equipment` replaces them all).
    pub fn set_equipment_modifier(&mut self, a: u8, id: impl Into<Cow<'static, str>>, amount: f64, op: u8) {
        self.put(a, id.into(), amount, op, true, true);
    }
    fn put(&mut self, a: u8, id: Cow<'static, str>, amount: f64, op: u8, transient: bool, from_equipment: bool) {
        self.touched |= 1 << a;
        if let Some(m) = self.mods.iter_mut().find(|m| m.attr == a && m.id == id) {
            if m.amount == amount && m.op == op {
                return;
            }
            m.amount = amount;
            m.op = op;
            m.transient = transient;
            m.from_equipment = from_equipment;
        } else {
            self.mods.push(Modifier { attr: a, id, amount, op, transient, from_equipment });
        }
        self.recompute(a);
    }
    /// The attributes of a mob that was read anew (`AttributeInstance.apply`): what `old` has that is
    /// not saved, from worn things and the like, goes on.
    pub fn keep_transient(&mut self, old: &Attrs) {
        for m in old.mods.iter().filter(|m| m.transient) {
            if self.modifier(m.attr, &m.id).is_none() {
                self.put(m.attr, m.id.clone(), m.amount, m.op, true, m.from_equipment);
            }
        }
    }
    /// The viewers know `old`: only what is different from it is news.
    pub fn told_like(&mut self, old: &Attrs) {
        let mods = |l: &[Modifier], a: u8| l.iter().filter(|m| m.attr == a).map(|m| (m.id.clone(), m.amount, m.op)).collect::<Vec<_>>();
        self.changed = old.changed;
        for a in 0..COUNT as u8 {
            if self.base(a) != old.base(a) || mods(&self.mods, a) != mods(&old.mods, a) {
                self.changed |= 1 << a;
            }
        }
    }

    /// Recompute every value (after base changes in bulk).
    pub fn recompute_all(&mut self) {
        for a in 0..COUNT as u8 {
            self.recompute(a);
        }
    }
    pub fn remove_modifier(&mut self, a: u8, id: &str) {
        let n = self.mods.len();
        self.mods.retain(|m| !(m.attr == a && m.id == id));
        if self.mods.len() != n {
            self.recompute(a);
        }
    }

    /// Vanilla `AttributeInstance.calculateValue`.
    fn recompute(&mut self, a: u8) {
        let v = value_of(a, self.base(a), &self.mods);
        if v != self.value[a as usize] {
            self.value[a as usize] = v;
            self.changed |= 1 << a;
        }
    }

    /// Syncable attributes that differ from the type's plain defaults (what a client needs
    /// on top of its own defaults): (id, base, modifiers).
    pub fn sync_list(&self, t: &MobType, all_changed: bool) -> Vec<(u8, f64, Vec<Modifier>)> {
        let mut out = Vec::new();
        for a in 0..COUNT as u8 {
            // (A sword's attack speed is nothing to a zombie: its type has no such attribute.)
            if SYNCABLE & (1 << a) == 0 || !self.has(a) {
                continue;
            }
            let has_mods = self.mods.iter().any(|m| m.attr == a);
            let default = t.attr(a).unwrap_or(INFO[a as usize].1);
            let differs = has_mods || (self.base(a) - default).abs() > 1e-9;
            if differs && (all_changed || self.changed & (1 << a) != 0) {
                out.push((a, self.base(a), self.mods.iter().filter(|m| m.attr == a).cloned().collect()));
            }
        }
        out
    }

    /// Syncable attributes changed since the last sync, whatever their value now.
    pub fn sync_changed(&self) -> Vec<(u8, f64, Vec<Modifier>)> {
        (0..COUNT as u8)
            .filter(|&a| SYNCABLE & self.changed & (1 << a) != 0 && self.has(a))
            .map(|a| (a, self.base(a), self.mods.iter().filter(|m| m.attr == a).cloned().collect()))
            .collect()
    }

    pub fn is_syncable(a: u8) -> bool {
        SYNCABLE & (1 << a) != 0
    }

    /// Attributes that vanilla looks at in a way that counts as touching them: the speed every
    /// tick (powder snow), and a rabbit's bite as it is made.
    fn always_saved(a: u8, t: &MobType) -> bool {
        match a {
            attr::MOVEMENT_SPEED => t.name != "ender_dragon",
            attr::ATTACK_DAMAGE => t.name == "rabbit",
            _ => false,
        }
    }

    /// Saved form (vanilla `attributes` list): the attributes this mob has touched (a missing
    /// entry loads as the default).
    /// `usual`: the base values a new one of its kind has. What a plugin says of its own kind
    /// is not saved with each of them.
    /// `lived`: it had a tick (its speed is looked at in the first one).
    pub fn to_nbt(&self, t: &MobType, lived: bool, usual: impl Fn(u8) -> Option<f64>) -> crate::nbt::Tag {
        use crate::nbt::{Compound, Tag};
        let mut list = Vec::new();
        for a in 0..COUNT as u8 {
            if !self.has(a) {
                continue;
            }
            let has_mods = self.mods.iter().any(|m| m.attr == a && !m.transient);
            let kinds_own = usual(a) != t.attr(a) && usual(a) == Some(self.base(a));
            let touched = self.touched & (1 << a) != 0 && !kinds_own;
            if !has_mods && !touched && !(Attrs::always_saved(a, t) && (lived || a != attr::MOVEMENT_SPEED)) {
                continue;
            }
            let mut c = Compound::new();
            c.insert("id", Tag::String(format!("minecraft:{}", INFO[a as usize].0)));
            c.insert("base", Tag::Double(self.base(a)));
            let mods: Vec<Tag> = self
                .mods
                .iter()
                .filter(|m| m.attr == a && !m.transient)
                .map(|m| {
                    let mut mc = Compound::new();
                    mc.insert("id", Tag::String(m.id.to_string()));
                    mc.insert("amount", Tag::Double(m.amount));
                    mc.insert("operation", Tag::String(["add_value", "add_multiplied_base", "add_multiplied_total"][m.op as usize % 3].to_string()));
                    Tag::Compound(mc)
                })
                .collect();
            if !mods.is_empty() {
                c.insert("modifiers", Tag::List(10, mods));
            }
            list.push(Tag::Compound(c));
        }
        Tag::List(10, list)
    }

    pub fn load_nbt(&mut self, list: &[crate::nbt::Tag]) {
        for t in list {
            let crate::nbt::Tag::Compound(c) = t else {
                continue;
            };
            let Some(id) = c.str("id") else { continue };
            let name = id.strip_prefix("minecraft:").unwrap_or(id);
            let Some(a) = INFO.iter().position(|i| i.0 == name) else {
                continue;
            };
            let a = a as u8;
            self.set_base(a, c.float("base").unwrap_or(0.0));
            if let Some(mods) = c.list("modifiers") {
                for m in mods.iter().filter_map(crate::game::attribute::read_modifier) {
                    self.set_modifier(a, m.id, m.amount, m.op);
                }
            }
        }
        self.changed = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::mob::types::get;
    use crate::game::mob::types_gen::id;

    #[test]
    fn modifiers() {
        let mut a = Attrs::new(get(id::ZOMBIE));
        assert!((a.get(attr::MOVEMENT_SPEED) - 0.23).abs() < 1e-6);
        a.set_modifier(attr::MOVEMENT_SPEED, "minecraft:baby", 0.5, 1);
        assert!((a.get(attr::MOVEMENT_SPEED) - 0.345).abs() < 1e-6);
        a.set_modifier(attr::MOVEMENT_SPEED, "minecraft:effect.speed", 0.2, 2);
        assert!((a.get(attr::MOVEMENT_SPEED) - 0.345 * 1.2).abs() < 1e-6);
        a.remove_modifier(attr::MOVEMENT_SPEED, "minecraft:baby");
        assert!((a.get(attr::MOVEMENT_SPEED) - 0.23 * 1.2).abs() < 1e-6);
        assert!(a.sync_list(get(id::ZOMBIE), true).iter().any(|x| x.0 == attr::MOVEMENT_SPEED));
    }
}
