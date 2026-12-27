//! Mob attributes (vanilla `AttributeMap`): base values from the type's defaults plus
//! modifiers (baby speed, effects, equipment, spawn bonuses...), with cached values.

use super::types::{self, MobType};
use super::types_gen::attr::{self, COUNT, INFO};
use super::types_gen;
use crate::plugin::mobs::Change;
use std::borrow::Cow;
use std::sync::OnceLock;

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

/// Next to a saved base value: whether it is what all of its kind had, by a plugin's word.
const AS_USUAL: &str = "flint:usual";

/// What every mob of a kind has of each attribute (vanilla `AttributeSupplier`).
#[derive(PartialEq)]
pub struct Usual {
    /// The base value, which is also what it comes to without modifiers.
    base: [f64; COUNT],
    /// Attributes the kind has at all.
    present: u64,
    /// What plugins say of this kind of the game's mobs: the values above have it already.
    pub change: Option<Change>,
}

impl Usual {
    /// The one table of a kind: all its mobs share it.
    fn of(ty: u16) -> &'static Usual {
        static TABLES: [OnceLock<Box<Usual>>; types_gen::COUNT] = [const { OnceLock::new() }; types_gen::COUNT];
        if let Some(changed) = crate::plugin::content::get().and_then(|c| c.changed_mob(ty)) {
            return changed;
        }
        TABLES[ty as usize].get_or_init(|| Box::new(Usual::made(ty)))
    }

    /// As the game has it.
    fn made(ty: u16) -> Usual {
        let mut base = std::array::from_fn(|i| INFO[i].1);
        let mut present = 0u64;
        for &(id, v) in types::get(ty).attrs {
            base[id as usize] = v;
            present |= 1 << id;
        }
        Usual { base, present, change: None }
    }

    /// The table of a kind that plugins change.
    pub fn changed(change: Change) -> Usual {
        let mut usual = Usual::made(change.ty);
        for &(a, v) in &change.attrs {
            usual.base[a as usize] = v;
        }
        Usual { change: Some(change), ..usual }
    }

    fn attr(&self, a: u8) -> Option<f64> {
        (self.present >> a & 1 != 0).then(|| self.base[a as usize])
    }
}

/// An attribute of one mob that is not as its kind has it.
#[derive(Clone, Copy, Debug)]
struct Own {
    base: f64,
    value: f64,
}

/// The attributes of a mob. Nearly all are what its kind has, so only those that are not are
/// kept with the mob: a full table of values takes 640 bytes, and mobs are kept twice.
pub struct Attrs {
    usual: &'static Usual,
    /// Those that are not as usual (bit per id); `own` has them by rising ids.
    owned: u64,
    own: Vec<Own>,
    mods: Vec<Modifier>,
    /// Attributes whose value changed since the clients were told (bit per id).
    pub changed: u64,
    present: u64,
    /// Attributes that ever had a base or a modifier of their own (`AttributeMap.getInstance`):
    /// those are saved even when they are back at the default.
    touched: u64,
}

crate::clone_fields!(Attrs {
    usual, owned, own, mods, changed, present, touched,
});

impl std::fmt::Debug for Attrs {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let all: Vec<_> = (0..COUNT as u8).map(|a| (self.base(a), self.get(a))).collect();
        f.debug_struct("Attrs").field("all", &all).field("mods", &self.mods).field("changed", &self.changed).field("present", &self.present).field("touched", &self.touched).finish()
    }
}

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
    pub fn new(ty: u16) -> Attrs {
        let usual = Usual::of(ty);
        Attrs { usual, owned: 0, own: Vec::new(), mods: Vec::new(), changed: 0, present: usual.present, touched: 0 }
    }

    /// What plugins say of all of its kind.
    #[inline]
    pub fn change(&self) -> Option<&'static Change> {
        self.usual.change.as_ref()
    }
    /// The base value it has in all of its kind that nobody did anything to.
    pub fn usual(&self, a: u8) -> Option<f64> {
        self.usual.attr(a)
    }

    /// Where `own` has an attribute, or would have it.
    #[inline]
    fn place(&self, a: u8) -> usize {
        (self.owned & ((1 << a) - 1)).count_ones() as usize
    }
    #[inline]
    fn own(&self, a: u8) -> Option<&Own> {
        if self.owned >> a & 1 == 0 { None } else { self.own.get(self.place(a)) }
    }
    fn put_own(&mut self, a: u8, base: f64, value: f64) {
        let at = self.place(a);
        let had = self.owned >> a & 1 != 0;
        let usual = self.usual.base[a as usize].to_bits();
        match (had, base.to_bits() != usual || value.to_bits() != usual) {
            (true, true) => self.own[at] = Own { base, value },
            (false, true) => {
                self.own.reserve_exact(1);
                self.own.insert(at, Own { base, value });
                self.owned |= 1 << a;
            }
            (true, false) => {
                self.own.remove(at);
                self.owned &= !(1 << a);
            }
            (false, false) => {}
        }
    }

    #[inline]
    pub fn get(&self, a: u8) -> f64 {
        self.own(a).map_or(self.usual.base[a as usize], |o| o.value)
    }
    #[inline]
    pub fn has(&self, a: u8) -> bool {
        self.present & (1 << a) != 0
    }
    pub fn base(&self, a: u8) -> f64 {
        self.own(a).map_or(self.usual.base[a as usize], |o| o.base)
    }
    pub fn set_base(&mut self, a: u8, v: f64) {
        // (No number at all is the attribute's default.)
        let v = if v.is_nan() { INFO[a as usize].1 } else { v };
        self.put_own(a, v, self.get(a));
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
            self.mods.reserve_exact(1);
            self.mods.push(Modifier { attr: a, id, amount, op, transient, from_equipment });
        }
        self.recompute(a);
    }
    /// The attributes of a mob that was read anew (`AttributeInstance.apply`): what `old` has that is
    /// not saved, from worn things and the like, goes on. (Not a child's speed: whether it is one was read, `setBaby`.)
    pub fn keep_transient(&mut self, old: &Attrs) {
        for m in old.mods.iter().filter(|m| m.transient && m.id != "minecraft:baby") {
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
        let base = self.base(a);
        let v = value_of(a, base, &self.mods);
        if v != self.get(a) {
            self.put_own(a, base, v);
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
    /// `usual`: the base values a new one of its kind has. What a plugin says of a kind is not
    /// saved with each of them, or stands there with a mark (`AS_USUAL`).
    /// `lived`: it had a tick (its speed is looked at in the first one).
    pub fn to_nbt(&self, t: &MobType, lived: bool, usual: impl Fn(u8) -> Option<f64>) -> crate::nbt::Tag {
        use crate::nbt::{Compound, Tag};
        let mut list = Vec::new();
        for a in 0..COUNT as u8 {
            if !self.has(a) {
                continue;
            }
            let has_mods = self.mods.iter().any(|m| m.attr == a && !m.transient);
            let usual = usual(a).filter(|u| Some(*u) != t.attr(a));
            let kinds_own = usual == Some(self.base(a));
            let touched = self.touched & (1 << a) != 0 && !kinds_own;
            if !has_mods && !touched && !(Attrs::always_saved(a, t) && (lived || a != attr::MOVEMENT_SPEED)) {
                continue;
            }
            let mut c = Compound::new();
            c.insert("id", Tag::String(format!("minecraft:{}", INFO[a as usize].0)));
            c.insert("base", Tag::Double(self.base(a)));
            // (That it is what the game would give it is said only where it would be taken for
            // that otherwise.)
            if kinds_own || usual.is_some() && t.attr(a) == Some(self.base(a)) {
                c.insert(AS_USUAL, Tag::Byte(kinds_own as i8));
            }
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

    /// `usual`: the base values a new one of its kind (`of`) has. One that was saved as all of its
    /// kind were has what they have today: a plugin may have come, gone or changed its mind.
    pub fn load_nbt(&mut self, list: &[crate::nbt::Tag], of: &MobType, usual: impl Fn(u8) -> Option<f64>) {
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
            let base = c.float("base").unwrap_or(0.0);
            let as_usual = if c.get(AS_USUAL).is_some() { c.flag(AS_USUAL) } else { of.attr(a) == Some(base) };
            self.set_base(a, usual(a).filter(|_| as_usual).unwrap_or(base));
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
        let mut a = Attrs::new(id::ZOMBIE);
        assert!((a.get(attr::MOVEMENT_SPEED) - 0.23).abs() < 1e-6);
        a.set_modifier(attr::MOVEMENT_SPEED, "minecraft:baby", 0.5, 1);
        assert!((a.get(attr::MOVEMENT_SPEED) - 0.345).abs() < 1e-6);
        a.set_modifier(attr::MOVEMENT_SPEED, "minecraft:effect.speed", 0.2, 2);
        assert!((a.get(attr::MOVEMENT_SPEED) - 0.345 * 1.2).abs() < 1e-6);
        a.remove_modifier(attr::MOVEMENT_SPEED, "minecraft:baby");
        assert!((a.get(attr::MOVEMENT_SPEED) - 0.23 * 1.2).abs() < 1e-6);
        assert!(a.sync_list(get(id::ZOMBIE), true).iter().any(|x| x.0 == attr::MOVEMENT_SPEED));
    }

    /// Whatever is done to them, they are what two full tables would say.
    #[test]
    fn like_full_tables() {
        let mut rng = crate::game::mob::Rng::seeded(7);
        for ty in 0..types_gen::COUNT as u16 {
            let t = get(ty);
            let mut a = Attrs::new(ty);
            let mut base: [f64; COUNT] = std::array::from_fn(|i| t.attr(i as u8).unwrap_or(INFO[i].1));
            let mut value = base;
            let mut changed = 0u64;
            for _ in 0..400 {
                let at = rng.int(COUNT as i32) as u8;
                let v = [0.0, 0.5, -3.0, 1e9, INFO[at as usize].1, t.attr(at).unwrap_or(1.0)][rng.int(6) as usize];
                let id = ["a", "b"][rng.int(2) as usize];
                match rng.int(3) {
                    0 => {
                        a.set_base(at, v);
                        base[at as usize] = v;
                    }
                    1 => a.set_modifier(at, id, v, rng.int(3) as u8),
                    _ => {
                        let had = a.modifier(at, id).is_some();
                        a.remove_modifier(at, id);
                        if !had {
                            continue;
                        }
                    }
                }
                let now = value_of(at, base[at as usize], a.modifiers());
                // (A modifier put on again as it was changes nothing.)
                if now != value[at as usize] {
                    value[at as usize] = now;
                    changed |= 1 << at;
                }
                for i in 0..COUNT {
                    assert_eq!((a.base(i as u8), a.get(i as u8)), (base[i], value[i]), "{} {}", t.name, INFO[i].0);
                }
                assert_eq!(a.changed, changed);
                assert_eq!(a.own.len(), a.owned.count_ones() as usize);
            }
        }
    }
}
