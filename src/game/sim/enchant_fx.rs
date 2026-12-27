//! The enchantments of data packs at work (vanilla's `EnchantmentHelper`): what they make of
//! damage, armour, shots and wear, and what they do in the world. The tables they are read
//! into are `game/enchant_fx.rs`; nobody comes here on a server whose packs bring none.
//!
//! An item that carries one of the packs' enchantments does everything it does through here,
//! vanilla's own enchantments on it included, so the effects run in vanilla's order.

use super::commands::predicate::{LootCtx, test_cond};
use super::explosion::Interaction;
use super::*;
use crate::game::attribute as attr;
use crate::game::command_out::CmdEvent;
use crate::game::enchant_fx::{self as ef, Act, Fx, Guard, SLOTS, Side, What, Worn};
use crate::game::kind;
use crate::game::mob::Damage;
use crate::game::mob::types::MobType;
use crate::game::predicate::Cond;
use crate::world::worldgen::feature::level::{Hm, P as At};
use crate::world::worldgen::feature::survive::View;
use crate::world::worldgen::rand::Random;

type P = [i32; 3];

/// The item an effect comes from (`EnchantedItemInUse`).
pub(super) struct InUse {
    pub owner: Option<i32>,
    /// Where its owner wears or holds it, by its place in `SLOTS`.
    pub slot: Option<usize>,
    /// The item itself where it is in nobody's hands: the bow an arrow came from. What the
    /// effects do to it stays in here (empty: it broke).
    pub loose: Option<ItemStack>,
}

/// What a weapon's enchantments make of a player's attack.
pub(super) struct Melee {
    /// Damage on top of the attack's own.
    pub bonus: f32,
    /// A smash's for each block fallen.
    pub per_block: f32,
    /// `getKnockback`, in half blocks a tick.
    pub knock: f32,
}

impl InUse {
    pub fn worn(owner: i32, slot: usize) -> InUse {
        InUse { owner: Some(owner), slot: Some(slot), loose: None }
    }
}

fn holds(s: Option<&Sim>, cond: &Option<Cond>, ctx: &LootCtx) -> bool {
    cond.as_ref().is_none_or(|c| test_cond(s, c, ctx, 0))
}

fn block_of(pos: [f64; 3]) -> P {
    pos.map(|c| c.floor() as i32)
}

/// `Mth.randomBetween`.
fn between(a: f32, b: f32) -> f32 {
    fastrand::f32() * (b - a) + a
}

/// Everything an item's enchantments make of a number, one after the other.
fn fold(s: Option<&Sim>, list: &[(&'static Fx, i32)], what: What, ctx: &mut LootCtx, mut v: f32, rng: &mut dyn FnMut() -> f32) -> f32 {
    for (fx, level) in list {
        ctx.level = *level;
        for w in fx.values(what) {
            if holds(s, &w.cond, ctx) {
                v = w.fx.apply(*level, v, rng);
            }
        }
    }
    v
}

/// A number that goes by an item alone (wear, piercing, experience of blocks): `tool` is what
/// the conditions see. `None`: nothing of the packs' is on the item, so the engine's own rules
/// say.
pub(crate) fn of_item(what: What, s: &ItemStack, tool: &ItemStack, v: f32, rng: &mut dyn FnMut() -> f32) -> Option<f32> {
    let list = ef::on(s);
    if list.is_empty() {
        return None;
    }
    let mut ctx = LootCtx { tool: Some(tool.clone()), ..Default::default() };
    Some(fold(None, &list, what, &mut ctx, v, rng))
}

/// `LivingEntity.doHurtEquipment`: whether what is worn wears down when its wearer is hurt.
/// Elytra do not, nor does netherite in fire.
pub(crate) fn wears_when_hurt(s: &ItemStack, kind: crate::game::DamageKind) -> bool {
    let equippable = match s.component("equippable") {
        Some(c) => c.as_compound().is_some_and(|c| !matches!(c.get("damage_on_hurt"), Some(crate::nbt::Tag::Byte(0)))),
        None => {
            let removed = s.components.as_ref().is_some_and(|c| c.get("!minecraft:equippable").is_some());
            !removed && s.info().equip_slot != crate::data::items::slot::NONE && s.info().name != "elytra"
        }
    };
    equippable && s.is_damageable() && !s.resists(kind)
}

/// How much of so much wear an item takes (`ItemStack.processDurabilityChange`): Unbreaking
/// spares it a part, armour less than anything else. Less than none mends it.
pub(crate) fn wear(s: &ItemStack, n: i32, rng: &mut dyn FnMut() -> f32) -> i32 {
    if n == 0 || s.is_empty() || !s.is_damageable() || s.component("unbreakable").is_some() {
        return 0;
    }
    if n < 0 {
        return n;
    }
    if let Some(v) = of_item(What::ItemDamage, s, s, n as f32, rng) {
        return v as i32;
    }
    let level = s.enchantment("unbreaking") as f32;
    if level == 0.0 {
        return n;
    }
    let armor = tags().item("enchantable/armor").is_some_and(|t| t.contains(s.enchants_as()));
    let spared = if armor { 2.0 * level / (5.0 * level + 5.0) } else { level / (level + 1.0) };
    (0..n).filter(|_| rng() >= spared).count() as i32
}

/// `ExperienceOrb.repairPlayerItems`: experience mends what is worn or held, one piece at a
/// time by chance; what is left goes to the player.
pub(super) fn mend(p: &mut Player, mut amount: i32) -> i32 {
    while amount > 0 {
        let Some(w) = mends(p, amount, &[]) else { return amount };
        if w.points == 0 {
            return 0;
        }
        mended(p, w.slot, w.points);
        amount -= w.costs;
    }
    0
}

/// What a bit of experience is about to repair, and how much of it that takes. (No points: all of it
/// is gone for nothing.)
pub(super) struct Mending {
    pub slot: usize,
    pub points: i32,
    pub costs: i32,
}

/// So many points of wear are gone from what is in a slot.
pub(super) fn mended(p: &mut Player, slot: usize, points: i32) {
    let mut s = p.inv.slots[slot].clone();
    s.set_damage((s.damage() as i32 - points).max(0) as u16);
    p.inv.set(slot, s);
}

/// Which piece so much experience mends, by chance, but none of those `spared`.
pub(super) fn mends(p: &Player, amount: i32, spared: &[usize]) -> Option<Mending> {
    let places = [p.inv.selected, inventory::OFFHAND, inventory::FEET, inventory::LEGS, inventory::CHEST, inventory::HEAD];
    let mut worn = Vec::new();
    for (slot, i) in places.into_iter().enumerate() {
        let s = &p.inv.slots[i];
        if s.is_empty() || !s.is_damageable() || s.damage() == 0 || spared.contains(&i) {
            continue;
        }
        let list = ef::on(s);
        let n = if list.is_empty() {
            (s.enchantment("mending") > 0) as usize
        } else {
            list.iter().filter(|(fx, _)| fx.works_in(slot) && !fx.values(What::RepairWithXp).is_empty()).count()
        };
        worn.extend(std::iter::repeat_n(i, n));
    }
    if worn.is_empty() {
        return None;
    }
    let i = worn[fastrand::usize(..worn.len())];
    let s = &p.inv.slots[i];
    // Two points of wear for one of experience (Mending).
    let most = of_item(What::RepairWithXp, s, s, amount as f32, &mut fastrand::f32).map_or(amount * 2, |v| v as i32).max(0);
    let fix = most.min(s.damage() as i32);
    if fix <= 0 {
        return Some(Mending { slot: i, points: 0, costs: 0 });
    }
    Some(Mending { slot: i, points: fix, costs: (fix as i64 * amount as i64 / most as i64) as i32 })
}

/// `SoundEvent.getRange`. (A plugin's own sound says how far it carries.)
fn sound_reach(id: &str, volume: f32, range: Option<f32>) -> f64 {
    let far = || crate::plugin::content::get().and_then(|c| c.sound(id)).map_or(16.0, |s| s.range as f64) * volume.max(1.0) as f64;
    range.map_or_else(far, f64::from)
}

/// The world as block predicates and state providers of effects see it.
pub(super) struct Live<'a>(pub(super) &'a Sim);

impl View for Live<'_> {
    fn get(&self, p: At) -> u16 {
        self.0.bs([p.x, p.y, p.z])
    }
    fn biome(&self, p: At) -> crate::world::worldgen::biome::BiomeId {
        View::biome(&*self.0.world, p)
    }
    fn height_at(&self, hm: Hm, x: i32, z: i32) -> i32 {
        View::height_at(&*self.0.world, hm, x, z)
    }
    fn anchors(&self) -> crate::world::worldgen::df::Anchors {
        View::anchors(&*self.0.world)
    }
    fn outside_height(&self, y: i32) -> bool {
        View::outside_height(&*self.0.world, y)
    }
    fn raw_brightness(&self, p: At) -> i32 {
        View::raw_brightness(&*self.0.world, p)
    }
    /// `UnobstructedPredicate` tries a whole block.
    fn unobstructed(&self, p: At) -> bool {
        !self.0.obstructed([p.x, p.y, p.z], kind::default_state("stone"))
    }
}

impl Sim {
    // ---------- who and what ----------

    /// Players, mobs, armour stands and the like (`LivingEntity`).
    pub(super) fn is_alive_being(&self, id: i32) -> bool {
        self.players.contains_key(&id) || self.mobs.list.get(&id).is_some_and(|m| m.t.has(MobType::LIVING))
    }

    /// What an entity holds and wears, in the order of `SLOTS`.
    pub(super) fn equipment_of(&self, id: i32) -> [Option<&ItemStack>; 8] {
        if let Some(p) = self.players.get(&id) {
            let s = |i: usize| Some(&p.inv.slots[i]);
            return [s(p.inv.selected), s(inventory::OFFHAND), s(inventory::FEET), s(inventory::LEGS), s(inventory::CHEST), s(inventory::HEAD), Some(&p.inv.tack[0]), Some(&p.inv.tack[1])];
        }
        match self.mobs.list.get(&id) {
            Some(m) => std::array::from_fn(|i| Some(&m.equipment[i])),
            None => [None; 8],
        }
    }

    fn in_slot(&self, id: i32, slot: usize) -> ItemStack {
        self.equipment_of(id)[slot].cloned().unwrap_or(ItemStack::EMPTY)
    }

    /// Whether anything of the packs' is on what an entity holds or wears.
    pub(super) fn fx_wears(&self, id: i32) -> bool {
        ef::any() && self.equipment_of(id).iter().flatten().any(|s| ef::has_any(s))
    }

    /// The packs' enchantments an entity has at work, by slot (`runIterationOnEquipment`).
    fn fx_worn(&self, id: i32) -> Vec<(usize, &'static Fx, i32)> {
        let mut out = Vec::new();
        for (slot, s) in self.equipment_of(id).iter().enumerate() {
            for (fx, level) in s.map_or(Vec::new(), ef::on) {
                if fx.works_in(slot) {
                    out.push((slot, fx, level));
                }
            }
        }
        out
    }

    // ---------- numbers ----------

    /// `Enchantment.damageContext`.
    fn damage_ctx(&self, victim: i32, d: &Damage) -> LootCtx {
        LootCtx { this: Some(victim), origin: self.ent_pos(victim), damage: Some(*d), ..Default::default() }
    }

    /// `Enchantment.entityContext`.
    fn entity_ctx(&self, id: i32) -> LootCtx {
        LootCtx { this: Some(id), origin: self.ent_pos(id), ..Default::default() }
    }

    /// What a weapon's enchantments make of a number about a blow (`modifyDamage`,
    /// `modifyKnockback`...). `None`: nothing of the packs' is on it.
    pub(super) fn fx_blow(&self, what: What, weapon: &ItemStack, victim: i32, d: &Damage, v: f32) -> Option<f32> {
        let list = ef::on(weapon);
        (!list.is_empty()).then(|| fold(Some(self), &list, what, &mut self.damage_ctx(victim, d), v, &mut fastrand::f32))
    }

    /// The same for a number about an entity: who shoots or fishes, a trident on its way back.
    pub(super) fn fx_entity(&self, what: What, item: &ItemStack, id: i32, v: f32) -> Option<f32> {
        let list = ef::on(item);
        (!list.is_empty()).then(|| fold(Some(self), &list, what, &mut self.entity_ctx(id), v, &mut fastrand::f32))
    }

    /// What a player's weapon makes of a melee attack on `target`. `spin`: the damage and the
    /// trident of a spin attack.
    pub(super) fn fx_melee(&self, id: i32, target: i32, spin: Option<&(f32, ItemStack)>) -> Option<Melee> {
        let p = self.players.get(&id)?;
        let weapon = spin.map_or_else(|| p.inv.held(), |s| &s.1);
        if !ef::has_any(weapon) {
            return None;
        }
        let base = spin.map_or_else(|| p.attr(attr::ATTACK_DAMAGE) as f32, |s| s.0);
        let smash = spin.is_none() && weapon.info().name == "mace" && super::mace::can_smash(p);
        let d = Damage::by(weapon.blow_kind(smash.then_some(DamageKind::MaceSmash), DamageKind::PlayerAttack), id);
        Some(Melee {
            bonus: self.fx_blow(What::Damage, weapon, target, &d, base)? - base,
            per_block: if smash { self.fx_blow(What::SmashPerBlock, weapon, target, &d, 0.0)? } else { 0.0 },
            knock: self.fx_blow(What::Knockback, weapon, target, &d, p.attr(attr::ATTACK_KNOCKBACK) as f32)?,
        })
    }

    /// The same for a mob's (`Mob.doHurtTarget`): its damage and how it throws the target.
    pub(super) fn fx_mob_blow(&mut self, id: i32, target: i32, d: &Damage, amount: f32, knock: Option<(f64, f64, f64)>) -> (f32, Option<(f64, f64, f64)>) {
        let weapon = self.in_slot(id, 0);
        let Some(m) = self.mobs.list.get(&id).filter(|_| ef::has_any(&weapon)) else { return (amount, knock) };
        let (base, yaw) = (m.attr(mob::types_gen::attr::ATTACK_KNOCKBACK) as f32, (m.yaw as f64).to_radians());
        let amount = self.fx_blow(What::Damage, &weapon, target, d, amount).unwrap_or(amount);
        let push = self.fx_blow(What::Knockback, &weapon, target, d, base).unwrap_or(base);
        if push <= 0.0 {
            return (amount, None);
        }
        if base <= 0.0
            && let Some(m) = self.mobs.list.get_mut(&id)
        {
            // `causeExtraKnockback` slows the attacker down.
            (m.vel[0], m.vel[2]) = (m.vel[0] * 0.6, m.vel[2] * 0.6);
        }
        (amount, Some((push as f64 * 0.5, yaw.sin(), -yaw.cos())))
    }

    /// `EnchantmentHelper.processMobExperience`: by everything the killer holds and wears.
    pub(super) fn fx_mob_xp(&self, killer: i32, killed: i32, xp: i32) -> i32 {
        if !ef::any() || !self.is_alive_being(killer) {
            return xp;
        }
        let mut ctx = self.entity_ctx(killed);
        self.fx_worn(killer).into_iter().fold(xp as f32, |v, (_, fx, level)| fold(Some(self), &[(fx, level)], What::MobXp, &mut ctx, v, &mut fastrand::f32)) as i32
    }

    /// What the packs' enchantments of victim and weapon make of a blow, worked out before it
    /// lands. `None`: there are none.
    pub(super) fn fx_guard(&self, victim: i32, d: &Damage) -> Option<Guard> {
        if !ef::any() {
            return None;
        }
        let wears = self.fx_wears(victim);
        let weapon = ef::on(&self.weapon_of(d));
        let attacker = d.attacker.filter(|a| self.fx_wears(*a));
        if !wears && weapon.is_empty() && attacker.is_none() {
            return None;
        }
        let mut ctx = self.damage_ctx(victim, d);
        let mut g = Guard::default();
        if wears {
            for (_, fx, level) in self.fx_worn(victim) {
                ctx.level = level;
                g.immune |= fx.immunity.iter().any(|w| holds(Some(self), &w.cond, &ctx));
            }
            // Item by item: what carries nothing of the packs' counts as ever.
            let mut points = 0.0;
            for (slot, s) in self.equipment_of(victim).iter().enumerate() {
                let Some(s) = s.filter(|s| !s.is_empty()) else { continue };
                let list = ef::on(s);
                if list.is_empty() {
                    if (2..7).contains(&slot) {
                        points += mob::combat::protection_points(s, d.kind) as f32;
                    }
                    continue;
                }
                let list: Vec<_> = list.into_iter().filter(|(fx, _)| fx.works_in(slot)).collect();
                points = fold(Some(self), &list, What::Protection, &mut ctx, points, &mut fastrand::f32);
            }
            g.protection = Some(points);
        }
        for (fx, level) in weapon {
            ctx.level = level;
            g.armor.extend(fx.values(What::Armor).iter().filter(|w| holds(Some(self), &w.cond, &ctx)).map(|w| (&w.fx, level)));
        }
        g.weapon = attacker.is_some_and(|a| ef::has_any(&self.in_slot(a, 0)));
        // `processEquipmentDropChance` is given the killer where it wants the victim: what the
        // killer wears counts for both sides, and what the victim wears never does.
        if let Some(a) = attacker {
            let worn = self.fx_worn(a);
            let mut ctx = self.damage_ctx(a, d);
            for side in [Side::Victim, Side::Attacker] {
                for (_, fx, level) in &worn {
                    ctx.level = *level;
                    let of = fx.drops.iter().filter(|e| e.enchanted == side && holds(Some(self), &e.when.cond, &ctx));
                    g.drops.extend(of.map(|e| (&e.when.fx, *level)));
                }
            }
        }
        Some(g)
    }

    /// `DamageSource.getWeaponItem`: what the one that dealt the blow has in hand, for a shot
    /// what it was shot with.
    fn weapon_of(&self, d: &Damage) -> ItemStack {
        let Some(id) = d.direct else { return ItemStack::EMPTY };
        match self.mobs.list.get(&id).filter(|m| mob::projectile::proj(m).is_some()) {
            Some(m) => mob::projectile::weapon(m).cloned().unwrap_or(ItemStack::EMPTY),
            None => self.in_slot(id, 0),
        }
    }

    // ---------- blows ----------

    /// `EnchantmentHelper.doPostAttackEffects`: a blow landed. First what the victim wears,
    /// then the weapon: the attacker's in hand, or the one given (a shot's; what happens to it
    /// is found in there afterwards).
    pub(super) fn post_attack(&mut self, victim: i32, d: &Damage, weapon: Option<&mut InUse>) {
        if !ef::any() {
            return;
        }
        if self.is_alive_being(victim) {
            for (slot, fx, level) in self.fx_worn(victim) {
                self.strike_fx(fx, level, &mut InUse::worn(victim, slot), Side::Victim, victim, d);
            }
        }
        let attacker = d.attacker.filter(|a| self.is_alive_being(*a));
        match (weapon, attacker) {
            (Some(w), Some(a)) => {
                let list = match (&w.loose, w.slot) {
                    (Some(s), _) => ef::on(s),
                    (None, slot) => ef::on(&self.in_slot(a, slot.unwrap_or(0))),
                };
                if w.loose.is_some() {
                    (w.owner, w.slot) = (Some(a), Some(0));
                }
                for (fx, level) in list {
                    if fx.works_in(0) {
                        self.strike_fx(fx, level, w, Side::Attacker, victim, d);
                    }
                }
            }
            // Nobody threw it: a trident all the same.
            (Some(w), None) if w.loose.as_ref().is_some_and(|s| s.info().name == "trident") => {
                (w.owner, w.slot) = (None, None);
                for (fx, level) in w.loose.as_ref().map_or(Vec::new(), ef::on) {
                    self.strike_fx(fx, level, w, Side::Attacker, victim, d);
                }
            }
            (None, Some(a)) => {
                for (fx, level) in ef::on(&self.in_slot(a, 0)) {
                    if fx.works_in(0) {
                        self.strike_fx(fx, level, &mut InUse::worn(a, 0), Side::Attacker, victim, d);
                    }
                }
            }
            _ => {}
        }
    }

    fn strike_fx(&mut self, fx: &'static Fx, level: i32, item: &mut InUse, side: Side, victim: i32, d: &Damage) {
        for e in fx.post_attack.iter().filter(|e| e.enchanted == side) {
            let mut ctx = self.damage_ctx(victim, d);
            ctx.level = level;
            if !holds(Some(self), &e.when.cond, &ctx) {
                continue;
            }
            let target = match e.affected {
                Side::Attacker => d.attacker,
                Side::DamagingEntity => d.direct,
                Side::Victim => Some(victim),
            };
            if let Some((t, pos)) = target.and_then(|t| Some((t, self.ent_pos(t)?))) {
                self.act(&e.when.fx, level, item, t, pos);
            }
        }
    }

    /// `EnchantmentHelper.doPostPiercingAttackEffects`: a spear was thrust.
    pub(super) fn post_piercing(&mut self, id: i32) {
        if !ef::any() {
            return;
        }
        for (fx, level) in ef::on(&self.in_slot(id, 0)) {
            if fx.works_in(0) {
                self.run_all(&fx.post_piercing, level, &mut InUse::worn(id, 0), id, None);
            }
        }
    }

    /// `EnchantmentHelper.onHitBlock`: a block was hit with something, by `entity` (the
    /// player, or the arrow or trident itself).
    pub(super) fn hit_block_fx(&mut self, item: &ItemStack, w: &mut InUse, entity: i32, at: [f64; 3], state: u16) {
        for (fx, level) in ef::on(item) {
            self.run_all(&fx.hit_block, level, w, entity, Some((at, state)));
        }
    }

    /// `EnchantmentHelper.onProjectileSpawned` for one item: the projectile just came to be.
    pub(super) fn spawned_fx(&mut self, w: &mut InUse, projectile: i32) {
        for (fx, level) in w.loose.as_ref().map_or(Vec::new(), ef::on) {
            self.run_all(&fx.spawned, level, w, projectile, None);
        }
    }

    /// Effects on an entity itself, each if its condition holds at that moment.
    fn run_all(&mut self, list: &'static [ef::When<Act>], level: i32, item: &mut InUse, id: i32, hit: Option<([f64; 3], u16)>) {
        for w in list {
            let mut ctx = self.entity_ctx(id);
            ctx.level = level;
            if let Some((at, state)) = hit {
                ctx.origin = Some(at);
                ctx.block = Some((state, block_of(at)));
            }
            let Some(pos) = ctx.origin else { return };
            if holds(Some(self), &w.cond, &ctx) {
                self.act(&w.fx, level, item, id, pos);
            }
        }
    }

    // ---------- every tick, and where one stands ----------

    /// The start of a living entity's tick (`LivingEntity.baseTick`): its `tick` effects, and those of
    /// the place when it is in another block. Its mob effects run down after that.
    pub(super) fn fx_tick(&mut self, id: i32) {
        let wears = self.fx_wears(id);
        if !wears && self.fx_state(id).is_none() {
            return;
        }
        if ef::any_ticking() {
            for (slot, fx, level) in self.fx_worn(id) {
                self.run_all(&fx.tick, level, &mut InUse::worn(id, slot), id, None);
            }
        }
        let Some(pos) = self.ent_pos(id) else { return };
        let (alive, spectator) = match self.players.get(&id) {
            Some(p) => (p.alive() && p.health > 0.0, p.gamemode == 3),
            None => (self.mobs.list.get(&id).is_some_and(|m| m.alive() && !m.removed), false),
        };
        let here = block_of(pos);
        // (Someone who has just put the first such thing on has been here before.)
        let new = self.players.get(&id).map(|p| p.age <= 1).or(self.mobs.list.get(&id).map(|m| m.age == 0)).unwrap_or(true);
        let was = self.fx_state(id).map_or((Some(here).filter(|_| !new), false), |w| (w.at, w.spectator));
        if spectator != was.1 {
            // `ServerPlayer.setGameMode`: a spectator's effects of the place end.
            if spectator {
                for slot in 0..SLOTS.len() {
                    self.fx_stop(id, slot);
                }
            }
            self.fx_state_mut(id).spectator = spectator;
        }
        if alive && !spectator && (was.0 != Some(here) || was.1) {
            self.fx_state_mut(id).at = Some(here);
            for slot in 0..SLOTS.len() {
                self.fx_places(id, slot);
            }
        }
    }

    /// `LivingEntity.detectEquipmentUpdates`, once its mob effects have run down: what the packs'
    /// enchantments on something else it has on or in hand do in this place.
    pub(super) fn fx_gear(&mut self, id: i32) {
        if !self.fx_wears(id) && self.fx_state(id).is_none() {
            return;
        }
        let here = self.ent_pos(id).map(block_of);
        let mut changed = [false; 8];
        for slot in 0..SLOTS.len() {
            let now = self.equipment_of(id)[slot].filter(|s| ef::has_any(s));
            let had = self.fx_state(id).map(|w| &w.seen[slot]).filter(|s| !s.is_empty());
            if now != had {
                changed[slot] = true;
                if had.is_some() {
                    self.fx_stop(id, slot);
                }
            }
        }
        for slot in (0..SLOTS.len()).filter(|s| changed[*s]) {
            let now = self.in_slot(id, slot);
            let now = if ef::has_any(&now) { now } else { ItemStack::EMPTY };
            let w = self.fx_state_mut(id);
            w.seen[slot] = now;
            w.at = w.at.or(here);
            self.fx_places(id, slot);
        }
        // (With the wear that this alone gave it.)
        for slot in (0..SLOTS.len()).filter(|s| changed[*s]) {
            let now = self.in_slot(id, slot);
            if ef::has_any(&now) {
                self.fx_state_mut(id).seen[slot] = now;
            }
        }
        if !self.fx_wears(id) && self.fx_state(id).is_some_and(|w| !w.spectator && w.active.is_empty() && w.seen.iter().all(|s| s.is_empty())) {
            match self.players.get_mut(&id) {
                Some(p) => p.fx = None,
                None => drop(self.mobs.list.get_mut(&id).and_then(|m| m.rare_mut()?.fx.take())),
            }
        }
    }

    /// A player starts to dig a block (`EnchantmentHelper.onHitBlock`).
    pub(super) fn dig_fx(&mut self, id: i32, p: P, state: u16) {
        let held = self.in_slot(id, 0);
        if ef::has_any(&held) {
            self.hit_block_fx(&held, &mut InUse::worn(id, 0), id, p.map(|c| c as f64 + 0.5), state);
        }
    }

    /// `ChangeItemDamage`.
    fn wear_in_use(&mut self, item: &mut InUse, n: i32) {
        let free = item.owner.and_then(|o| self.players.get(&o)).is_some_and(|p| p.gamemode == 1);
        if free {
            return;
        }
        if let Some(s) = &mut item.loose {
            let n = wear(s, n, &mut fastrand::f32);
            if n == 0 {
                return;
            }
            let d = (s.damage() as i32 + n).max(0) as u16;
            if d < s.max_damage() {
                s.set_damage(d);
                return;
            }
            *s = ItemStack::EMPTY;
            // Whose hands it is taken to be in (`onEquippedItemBroken`).
            if let (Some(o), Some(slot)) = (item.owner, item.slot) {
                self.item_broke(o, slot);
            }
            return;
        }
        let (Some(o), Some(slot)) = (item.owner, item.slot) else { return };
        if let Some(p) = self.players.get_mut(&o) {
            let i = [p.inv.selected, inventory::OFFHAND, inventory::FEET, inventory::LEGS, inventory::CHEST, inventory::HEAD];
            if let Some(&i) = i.get(slot) {
                wear_item(p, i, n);
            }
        } else {
            self.wear_mob_item(o, slot, n);
        }
    }

    /// The sound and splinters of something that broke in a slot.
    fn item_broke(&mut self, id: i32, slot: usize) {
        if let Some(at) = self.players.get(&id).map(|p| p.eye()) {
            self.broadcast(Event::ItemBroke { id, slot: slot as u8 });
            self.broadcast_near(at, 64.0, Event::break_sound(at));
        } else if let Some(m) = self.mobs.list.get_mut(&id) {
            m.tracker.early.push(mob::track::MobUpdate::Event { id, event: mob::combat::break_event(slot) });
        }
    }

    fn fx_state(&self, id: i32) -> Option<&Worn> {
        match self.players.get(&id) {
            Some(p) => p.fx.as_deref(),
            None => self.mobs.list.get(&id)?.fx.as_deref(),
        }
    }

    /// An entity that is known to be there.
    fn fx_state_mut(&mut self, id: i32) -> &mut Worn {
        if self.players.contains_key(&id) {
            return self.players.get_mut(&id).unwrap().fx.get_or_insert_default();
        }
        match self.mobs.list.get_mut(&id) {
            Some(m) => m.fx.get_or_insert_default(),
            None => {
                // Gone by its own effects: something to write to all the same.
                self.eng.fx_gone = Default::default();
                &mut self.eng.fx_gone
            }
        }
    }

    /// `Enchantment.runLocationChangedEffects` for the item in one slot.
    fn fx_places(&mut self, id: i32, slot: usize) {
        for (fx, level) in ef::on(&self.in_slot(id, slot)) {
            if !fx.works_in(slot) {
                continue;
            }
            for (i, w) in fx.location.iter().enumerate() {
                self.fx_place(id, slot, (fx.id, i), w, level);
            }
        }
    }

    /// One effect of the place someone is in: `of` whose it is, and which (`ef::Active`).
    fn fx_place(&mut self, id: i32, slot: usize, of: (u16, usize), w: &'static ef::When<Act>, level: i32) {
        let Some(pos) = self.ent_pos(id) else { return };
        let on = self.fx_state(id).is_some_and(|s| s.is_active(slot, of.0, of.1));
        let mut ctx = self.entity_ctx(id);
        (ctx.level, ctx.active) = (level, Some(on));
        if holds(Some(self), &w.cond, &ctx) {
            if !on {
                let was = self.fx_modifiers(id);
                self.fx_state_mut(id).active.push(ef::Active { slot: slot as u8, id: of.0, index: of.1 as u16, level });
                if w.fx.has_attribute() {
                    self.fx_attributes(id, was);
                }
            }
            self.act(&w.fx, level, &mut InUse::worn(id, slot), id, pos);
        } else if on {
            let was = self.fx_modifiers(id);
            self.fx_state_mut(id).active.retain(|a| (a.slot as usize, a.id, a.index as usize) != (slot, of.0, of.1));
            if w.fx.has_attribute() {
                self.fx_attributes(id, was);
            }
        }
    }

    /// A sulfur cube has come to another place, or has something else inside: what a data pack
    /// makes of that (`SulfurCube.onChangedBlock`).
    pub(super) fn fx_cube(&mut self, id: i32) {
        use crate::game::mob::kinds::sulfur_cube;
        const BODY: usize = 6;
        let Some(m) = self.mobs.list.get(&id) else { return };
        let effects = sulfur_cube::effects(m);
        let ended = |a: &ef::Active| a.id == ef::OF_A_CUBE && !effects.contains(&(a.index as usize));
        if m.fx.as_ref().is_some_and(|w| w.active.iter().any(ended)) {
            let was = self.fx_modifiers(id);
            self.fx_state_mut(id).active.retain(|a| !ended(a));
            self.fx_attributes(id, was);
        }
        for &i in effects {
            if let Some(w) = sulfur_cube::effect(i) {
                self.fx_place(id, BODY, (ef::OF_A_CUBE, i), w, 1);
            }
        }
    }

    /// `Enchantment.stopLocationBasedEffects` for everything one slot started.
    fn fx_stop(&mut self, id: i32, slot: usize) {
        if self.fx_state(id).is_some_and(|w| w.active.iter().any(|a| a.slot as usize == slot)) {
            let was = self.fx_modifiers(id);
            self.fx_state_mut(id).active.retain(|a| a.slot as usize != slot);
            self.fx_attributes(id, was);
        }
    }

    /// What the effects of its place do to its attributes, by attribute and name of the modifier.
    fn fx_modifiers(&self, id: i32) -> Vec<(u8, String)> {
        let mut l = Vec::new();
        if let Some(w) = self.fx_state(id) {
            w.modifiers(&mut |a, name, _, _| l.push((a, name)));
        }
        l
    }

    /// The attributes of a place's effects came or went; `was`: those there were before. What it wears
    /// counts from its own look at that on (`mob::tick::lives`).
    fn fx_attributes(&mut self, id: i32, was: Vec<(u8, String)>) {
        if let Some(p) = self.players.get_mut(&id) {
            p.refresh_attrs();
        } else if let Some(m) = self.mobs.list.get_mut(&id) {
            for (a, name) in was {
                m.attrs.remove_modifier(a, &name);
            }
            if let Some(fx) = m.fx.clone() {
                fx.modifiers(&mut |a, name, amount, op| m.attrs.set_equipment_modifier(a, name, amount, op));
            }
        }
    }

    // ---------- what an effect does ----------

    /// `EnchantmentEntityEffect.apply`: to an entity, at a place.
    fn act(&mut self, a: &'static Act, level: i32, item: &mut InUse, id: i32, pos: [f64; 3]) {
        let mut rng = Random::xoroshiro(fastrand::i64(..));
        let off = |o: &[i32; 3]| {
            let b = block_of(pos);
            [b[0] + o[0], b[1] + o[1], b[2] + o[2]]
        };
        match a {
            Act::AllOf(l) => {
                for a in l {
                    self.act(a, level, item, id, pos);
                }
            }
            Act::Effect { ids, duration, amplifier } => {
                if ids.is_empty() {
                    return;
                }
                let effect = ids[fastrand::usize(..ids.len())];
                let ticks = java_round(between(duration[0].at(level), duration[1].at(level)) * 20.0);
                let amp = java_round(between(amplifier[0].at(level), amplifier[1].at(level))).clamp(0, 255);
                let e = crate::game::effect::Effect::new(effect, ticks, amp as u8);
                if self.players.contains_key(&id) {
                    self.add_effect(id, e);
                } else if self.is_alive_being(id) && self.plugin_mob_effect(id, &e, None) {
                    self.with_mob(id, |m, _| mob::combat::add_effect(m, e));
                }
            }
            Act::WearItem(n) => self.wear_in_use(item, n.at(level) as i32),
            Act::Damage { amount, kind } => {
                let amount = between(amount[0].at(level), amount[1].at(level));
                if self.players.contains_key(&id) {
                    self.hurt(id, amount, *kind, item.owner, 0.0);
                } else if self.mobs.list.contains_key(&id) {
                    self.hurt_mob(id, amount, *kind, item.owner);
                } else {
                    self.entity_hurt(id, *kind, amount, None);
                }
            }
            Act::Explode(x) => {
                let at = [0, 1, 2].map(|i| pos[i] + x.offset[i]);
                let how = match x.interaction {
                    "none" => Interaction::None,
                    "block" => Interaction::Block,
                    "mob" => Interaction::Mob,
                    "tnt" => Interaction::Tnt,
                    _ => Interaction::Trigger,
                };
                let by = x.by_user.then_some(id);
                let blast = Blast::Own(x.blast, level.clamp(0, 255) as u8);
                let special = super::explosion::Special { damage: x.damage, blast, ..Default::default() };
                self.explode_ext(at, x.radius.at(level).max(0.0), x.fire, how, by, by, special);
            }
            Act::Ignite(seconds) => {
                let ticks = (seconds.at(level) * 20.0).floor() as i32;
                self.ignite_any(id, ticks);
            }
            Act::Impulse { direction, scale, magnitude } => {
                let Some(e) = self.ent(id) else { return };
                let d = from_look(*direction, e.rot[1], e.rot[0]);
                let m = magnitude.at(level) as f64;
                let push = [0, 1, 2].map(|i| d[i] * scale[i] * m);
                if let Some(p) = self.players.get_mut(&id) {
                    let v = &mut p.melee.server_vel;
                    *v = [v[0] + push[0], v[1] + push[1], v[2] + push[2]];
                    let v = *v;
                    p.impulse_grace = p.impulse_grace.max(10);
                    p.send(Event::Velocity(v));
                } else if let Some(v) = self.entity_velocity(id) {
                    self.set_entity_velocity(id, [v[0] + push[0], v[1] + push[1], v[2] + push[2]]);
                    if let Some(m) = self.mobs.list.get_mut(&id).filter(|m| m.t.has(MobType::LIVING)) {
                        m.impulse.0 = m.impulse.0.max(10);
                    }
                }
            }
            Act::Exhaust(n) => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.add_exhaustion(n.at(level));
                }
            }
            Act::Sound { sounds, volume, pitch } => {
                if self.mobs.list.get(&id).is_some_and(|m| m.silent) {
                    return;
                }
                let s = &sounds[(level - 1).clamp(0, sounds.len() as i32 - 1) as usize];
                let (volume, pitch) = (volume.sample(&mut rng), pitch.sample(&mut rng));
                let category = match self.players.get(&id) {
                    Some(_) => 7,
                    None => self.mobs.list.get(&id).map_or(6, |m| m.b.sound_source(m)),
                };
                self.fx_sound(s, category, pos, volume, pitch);
            }
            Act::ReplaceBlock { offset, when, state, event } => {
                let p = off(offset);
                self.fx_replace(p, when.as_ref(), state, *event, id, &mut rng);
            }
            Act::ReplaceDisk { radius, height, offset, when, state, event } => {
                if self.mobs.list.get(&id).is_some_and(|m| m.t.is_a(mob::types_gen::base::MOB)) && !self.rules.bool("mob_griefing") {
                    return;
                }
                let c = off(offset);
                let (r, h) = (radius.at(level) as i32, height.at(level) as i32);
                let top = (h - 1).min(0);
                for z in c[2] - r..=c[2] + r {
                    for y in c[1].min(c[1] + top)..=c[1].max(c[1] + top) {
                        for x in c[0] - r..=c[0] + r {
                            if (x as f64 + 0.5 - pos[0]).powi(2) + (z as f64 + 0.5 - pos[2]).powi(2) < (r as i64 * r as i64) as f64 {
                                self.fx_replace([x, y, z], when.as_ref(), state, *event, id, &mut rng);
                            }
                        }
                    }
                }
            }
            Act::Function(f) => self.fx_function(f, id, pos),
            Act::SetProperties { properties, offset, event } => {
                let p = off(offset);
                let old = self.bs(p);
                let new = properties.iter().fold(old, |s, (k, v)| if kind::value(s, k).is_some() { kind::set_str(s, k, v) } else { s });
                if new != old && self.set_and_update(p, new) {
                    if let Some(e) = event {
                        self.game_event_at(*e, p, GameCtx::by(id));
                    }
                }
            }
            Act::Particles { particle, at, speed, scale } => {
                let Some(e) = self.ent(id) else { return };
                let v = self.known_motion(id);
                let mut place = |p: &ef::Place, at: f64, mid: f64, span: f64| {
                    let base = if p.in_box { mid + (fastrand::f64() - 0.5) * (span as f32 * p.scale) as f64 } else { at };
                    base + p.offset as f64
                };
                let from = [
                    place(&at[0], pos[0], pos[0], e.width),
                    place(&at[1], pos[1], pos[1] + (e.height as f32 / 2.0) as f64, e.height),
                    place(&at[0], pos[2], pos[2], e.width),
                ];
                let mut go = |s: &ef::Speed, v: f64| (v * s.of_movement as f64 + s.base.sample(&mut rng) as f64) as f32;
                let delta = [go(&speed[0], v[0]), go(&speed[1], v[1]), go(&speed[0], v[2])];
                let speed = scale.sample(&mut rng);
                self.broadcast_near(from, 32.0, Event::Cmd(Arc::new(CmdEvent::Particle { particle: particle.clone(), force: false, pos: from, delta, speed, count: 0 })));
            }
            Act::Summon { types, join_team } => self.fx_summon(types, *join_team, item.owner, id, pos),
            // Worked out with the others by `fx_attributes`.
            Act::Attribute(_) => {}
        }
    }

    /// `Entity.igniteForTicks`.
    fn ignite_any(&mut self, id: i32, ticks: i32) {
        if self.players.contains_key(&id) {
            self.ignite_player(id, ticks, crate::plugin::FireCause::Other.into());
        } else if let Some(m) = self.mobs.list.get_mut(&id) {
            mob::motion::ignite_for_ticks(m, ticks, Some(crate::plugin::FireCause::Other.into()));
            if m.fire_ticks > 0 {
                m.data.set_flag(mob::types_gen::meta::ENTITY_SHARED_FLAGS, mob::data::flag::ON_FIRE, true);
            }
        } else {
            self.entity_ignite(id, ticks);
        }
    }

    /// A sound of a file's, for everyone near (`Level.playSound`).
    pub(super) fn fx_sound(&self, ef::Heard { id, range }: &ef::Heard, category: u8, pos: [f64; 3], volume: f32, pitch: f32) {
        let range = *range;
        self.fx_heard(id, pos, volume, range, CmdEvent::Sound { id: id.to_string(), range, category, pos, volume, pitch, seed: fastrand::i64(..) });
    }

    /// The same, but not for the Java player whose own game plays it.
    pub(super) fn fx_sound_except(&self, by: Option<i32>, h: &ef::Heard, category: u8, pos: [f64; 3]) {
        let by = by.filter(|id| self.players.get(id).is_some_and(|p| p.snap.edition == Edition::Java));
        let told = CmdEvent::Sound { id: h.id.clone(), range: h.range, category, pos, volume: 1.0, pitch: 1.0, seed: fastrand::i64(..) };
        self.broadcast_near_except(by, pos, sound_reach(&h.id, 1.0, h.range), Event::Cmd(Arc::new(told)));
    }

    /// The same from an entity: it goes along with it.
    pub(super) fn fx_sound_from(&self, entity: i32, ef::Heard { id, range }: &ef::Heard, category: u8, pos: [f64; 3]) {
        let range = *range;
        self.fx_heard(id, pos, 1.0, range, CmdEvent::SoundFrom { entity, id: id.to_string(), range, category, pos, volume: 1.0, pitch: 1.0, seed: fastrand::i64(..) });
    }

    fn fx_heard(&self, id: &str, pos: [f64; 3], volume: f32, range: Option<f32>, told: CmdEvent) {
        self.broadcast_near(pos, sound_reach(id, volume, range), Event::Cmd(Arc::new(told)));
    }

    fn fx_replace(
        &mut self,
        p: P,
        when: Option<&crate::world::worldgen::feature::predicate::BlockPred>,
        state: &crate::world::worldgen::feature::state::StateP,
        event: Option<GameEvent>,
        by: i32,
        rng: &mut Random,
    ) {
        let at = At { x: p[0], y: p[1], z: p[2] };
        let live = Live(self);
        if when.is_some_and(|w| !w.test(&live, at)) {
            return;
        }
        let new = state.get(&live, rng, at);
        if self.set_and_update(p, new) {
            if let Some(e) = event {
                self.game_event_at(e, p, GameCtx::by(by));
            }
        }
    }

    /// `SummonEntityEffect`.
    fn fx_summon(&mut self, types: &[String], join_team: bool, owner: Option<i32>, id: i32, pos: [f64; 3]) {
        let b = block_of(pos);
        if types.is_empty() || !(-20_000_000..20_000_000).contains(&b[1]) || b[0].abs() >= 30_000_000 || b[2].abs() >= 30_000_000 {
            return;
        }
        let name = &types[fastrand::usize(..types.len())];
        let team = join_team.then(|| self.team_of(id)).flatten();
        let new = if name == "lightning_bolt" {
            let cause = owner.filter(|o| self.players.contains_key(o));
            if !self.plugin_lightning(pos, crate::plugin::BoltCause::Enchantment, owner) {
                return;
            }
            Some(self.strike_lightning(pos, cause, false))
        } else {
            self.fx_spawn(name, pos)
        };
        if let (Some(team), Some(new)) = (team, new) {
            let holder = self.score_name(new);
            self.join_team(&holder.to_string(), &team);
        }
    }
}

/// `java.lang.Math.round(float)`.
fn java_round(v: f32) -> i32 {
    (v as f64 + 0.5).floor() as i32
}

/// A direction out of someone's view into the world's (`Entity.getLookQuaternion`): x to
/// their left, y up, z ahead.
fn from_look(d: [f64; 3], pitch: f32, yaw: f32) -> [f64; 3] {
    let (p, y) = ((pitch as f64).to_radians(), (-yaw as f64).to_radians());
    // First about x by the pitch, then about y by the yaw.
    let (sp, cp) = p.sin_cos();
    let v = [d[0], d[1] * cp - d[2] * sp, d[1] * sp + d[2] * cp];
    let (sy, cy) = y.sin_cos();
    [v[0] * cy + v[2] * sy, v[1], -v[0] * sy + v[2] * cy]
}
