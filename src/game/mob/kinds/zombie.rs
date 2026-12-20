//! Zombies and husks (vanilla `Zombie`, `Husk`, `ZombieAttackGoal`): they hunt players,
//! villagers, iron golems and baby turtles, burn in daylight (zombies), call reinforcements on
//! hard difficulty, set targets on fire while burning (husks give hunger instead), spawn with
//! armour and weapons by local difficulty, and turn into drowned after a minute under water
//! (husks into zombies) or into frostbites in powder snow.
//!
//! Not yet: camel husk jockeys, picking up items,
//! MoveThroughVillageGoal (no village points of interest yet), turtle egg trampling,
//! door breaking, spears and villager infection.

use super::super::difficulty::{self, Local};
use super::super::goals::basic::{LookAtPlayer, LookTarget, RandomLookAround, RandomStroll};
use super::super::goals::combat::MeleeAttack;
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget};
use super::super::scene::Ent;
use super::super::spawn::{self, Group};
use super::super::types_gen::{attr, base, id as ty, meta};
use super::super::{Action, Cx, Damage, Difficulty, Mob, OnHit, SpawnReason, Spawned, combat, convert, slot};
use super::{Behavior, Kind};
use crate::game::effect::Effect;

/// The drowning or freezing countdown of a `ConversionTracker`.
#[derive(Clone, Copy, Debug)]
pub struct Affliction {
    /// Ticks afflicted so far (-1 after it stopped).
    pub time: i32,
    /// Ticks left of the conversion once it started.
    pub conversion: i32,
}

impl Default for Affliction {
    fn default() -> Affliction {
        Affliction { time: 0, conversion: 0 }
    }
}

/// Vanilla `Zombie` (and `Husk` when `husk`).
pub struct Zombie {
    husk: bool,
}
pub static ZOMBIE: Zombie = Zombie { husk: false };
pub static HUSK: Zombie = Zombie { husk: true };

const BABY_SPEED: &str = "minecraft:baby";
const CALLER_CHARGE: &str = "minecraft:reinforcement_caller_charge";
const CALLEE_CHARGE: &str = "minecraft:reinforcement_callee_charge";
const LEADER_BONUS: &str = "minecraft:leader_zombie_bonus";
const RANDOM_BONUS: &str = "minecraft:zombie_random_spawn_bonus";

fn state(m: &mut Mob) -> (&mut bool, &mut Affliction, &mut Affliction) {
    if !matches!(m.kind, Kind::Zombie { .. }) {
        m.kind = Kind::Zombie { doors: false, drown: Affliction::default(), freeze: Affliction::default() };
    }
    match &mut m.kind {
        Kind::Zombie { doors, drown, freeze } => (doors, drown, freeze),
        _ => unreachable!(),
    }
}

/// `Zombie.setBaby`: the data flag and the baby speed bonus (+50% of the base speed).
pub fn set_baby(m: &mut Mob, baby: bool) {
    m.baby_age = if baby { -1 } else { 0 };
    m.data.set_bool(meta::ZOMBIE_BABY, baby);
    m.attrs.remove_modifier(attr::MOVEMENT_SPEED, BABY_SPEED);
    if baby {
        m.attrs.set_transient(attr::MOVEMENT_SPEED, BABY_SPEED, 0.5, 1);
    }
}

pub fn can_break_doors(m: &Mob) -> bool {
    matches!(m.kind, Kind::Zombie { doors: true, .. })
}

/// `Zombie.setCanBreakDoors` (the BreakDoorGoal itself comes with door breaking).
pub fn set_can_break_doors(m: &mut Mob, on: bool) {
    *state(m).0 = on;
}

/// `ZombieGroupData`: a group shares the first zombie's baby roll.
fn zombie_group(m: &mut Mob, group: &mut Group) {
    if !group.started {
        *group = Group { started: true, baby: m.rng.float() < 0.05, flag: true, ..Group::default() };
    }
}

/// The chicken jockey part of `Zombie.finalizeSpawn` for a baby: 5% ride the first chicken
/// nearby that nothing rides, else 5% bring a new chicken along.
fn chicken_jockey(m: &mut Mob, cx: &mut Cx) {
    if m.rng.float() < 0.05 {
        let area = m.bb().inflate(5.0, 3.0, 5.0);
        let free = |e: &&Ent| e.ty == ty::CHICKEN && e.alive() && !e.has(Ent::RIDDEN) && e.vehicle.is_none();
        if let Some(c) = cx.scene.touching(&area).find(free) {
            m.jockey = Some(super::super::Jockey::Ride(c.id));
        }
    } else if m.rng.float() < 0.05 {
        let mut c = Mob::new(ty::CHICKEN, 0, m.pos, SpawnReason::Jockey);
        (c.yaw, c.head_yaw, c.body_yaw) = (m.yaw, m.yaw, m.yaw);
        let b = c.b;
        b.finalize_spawn(&mut c, cx, &mut Group::default());
        super::animal::set_chicken_jockey(&mut c, true);
        m.jockey = Some(super::super::Jockey::RideNew(Box::new(c)));
    }
}

/// `Zombie.handleAttributes`: random reinforcement chance, knockback resistance and follow range;
/// 5% of the special multiplier makes a leader with more health that breaks doors.
pub fn handle_attributes(m: &mut Mob, special: f32, reason: SpawnReason) {
    let chance = m.rng.double() * 0.1f32 as f64;
    m.attrs.set_base(attr::SPAWN_REINFORCEMENTS, chance);
    let kb = m.rng.double() * 0.05f32 as f64;
    m.attrs.set_modifier(attr::KNOCKBACK_RESISTANCE, "minecraft:random_spawn_bonus", kb, 0);
    let follow = m.rng.double() * 1.5 * special as f64;
    if follow > 1.0 {
        m.attrs.set_modifier(attr::FOLLOW_RANGE, RANDOM_BONUS, follow, 2);
    }
    if m.rng.float() < special * 0.05 {
        let r = m.rng.double() * 0.25 + 0.5;
        m.attrs.set_modifier(attr::SPAWN_REINFORCEMENTS, LEADER_BONUS, r, 0);
        let h = m.rng.double() * 3.0 + 1.0;
        m.attrs.set_modifier(attr::MAX_HEALTH, LEADER_BONUS, h, 2);
        if !matches!(reason, SpawnReason::Conversion | SpawnReason::Load | SpawnReason::Dimension) {
            m.health = m.max_health();
        }
        set_can_break_doors(m, true);
    }
}

fn villager(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    super::super::types::get(e.ty).is_a(base::ABSTRACTVILLAGER)
}
fn iron_golem(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::IRON_GOLEM
}
fn baby_turtle_on_land(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::TURTLE && e.has(Ent::BABY) && !e.has(Ent::IN_WATER)
}

impl Zombie {
    /// `convertsToWhenDrowning` / `convertsToWhenFreezing`, the level event they play on Java
    /// and the matching Bedrock sound.
    fn conversion(&self, freezing: bool) -> (u16, i32, &'static str) {
        match (self.husk, freezing) {
            (true, _) => (ty::ZOMBIE, 1041, "convert_husk_to_zombie"),
            (false, false) => (ty::DROWNED, 1040, "convert_to_drowned"),
            (false, true) => (ty::FROSTBITE, 1056, "convert_to_frostbite"),
        }
    }

    /// `ConversionTracker.tick` for drowning (600 ticks with the eyes under water, then 300)
    /// and freezing (140 ticks in powder snow without freeze-immune armour, then 300).
    fn tick_conversions(&self, m: &mut Mob, cx: &mut Cx) {
        if !m.alive() || m.no_ai {
            return;
        }
        for freezing in [false, true] {
            let afflicted = if freezing { m.in_powder_snow && !wears_freeze_immune(m) } else { m.under_water() };
            let (flag, total, convert_time) =
                if freezing { (meta::ZOMBIE_FROSTBITE_CONVERSION, 140, 300) } else { (meta::ZOMBIE_DROWNED_CONVERSION, 600, 300) };
            let converting = m.data.bool(flag);
            let a = if freezing { state(m).2 } else { state(m).1 };
            let mut start = false;
            let mut done = false;
            if afflicted {
                if converting {
                    a.conversion -= 1;
                    done = a.conversion < 0;
                } else {
                    a.time += 1;
                    if a.time >= total {
                        a.conversion = convert_time;
                        start = true;
                    }
                }
            } else {
                a.time = -1;
                if converting {
                    m.data.set_bool(flag, false);
                }
            }
            if start {
                m.data.set_bool(flag, true);
            }
            if done {
                let (to, event, bedrock) = self.conversion(freezing);
                let mut new = convert::single(m, to, convert::Params { keep_equipment: true, preserve_loot: true });
                let special = difficulty::at(cx, new.block_pos()).special();
                handle_attributes(&mut new, special, SpawnReason::Conversion);
                if !new.silent {
                    let p = new.block_pos();
                    cx.push(Action::LevelEvent { pos: p, java: event, bedrock: 0, data: 0 });
                    cx.push(Action::Sound { java: "", bedrock, pos: new.pos, volume: 1.0, pitch: 1.0, source: 5, mob: Some((to, new.is_baby())), block: 0 });
                }
                convert::finish(m, cx, new);
                return;
            }
        }
    }

    /// `Zombie.hurtServer` after a hit: on hard difficulty, maybe call a reinforcement 7 to 40
    /// blocks away that goes for the same target.
    fn reinforce(&self, m: &mut Mob, cx: &mut Cx, d: &Damage) {
        let target = m.target.or(d.attacker.filter(|a| cx.scene.get(*a).is_some_and(|e| e.living())));
        let Some(target) = target else { return };
        if cx.difficulty != Difficulty::Hard || (m.rng.float() as f64) >= m.attr(attr::SPAWN_REINFORCEMENTS) || !cx.spawn_monsters {
            return;
        }
        let [x, y, z] = [m.pos[0].floor() as i32, m.pos[1].floor() as i32, m.pos[2].floor() as i32];
        let t = m.t;
        let lv = spawn::Level { seed: 0, sea_level: cx.dim.sea_level, worldgen: false };
        for _ in 0..50 {
            let mut off = || m.rng.range(7, 40) * m.rng.range(-1, 1);
            let (xt, yt, zt) = (x + off(), y + off(), z + off());
            let p = [xt, yt, zt];
            if !spawn::placement_ok(t, cx.view, p) || !spawn::check_rules(t, cx, &lv, SpawnReason::Reinforcement, p, &mut m.rng) {
                continue;
            }
            let mut r = Mob::new(m.ty, 0, [xt as f64, yt as f64, zt as f64], SpawnReason::Reinforcement);
            let bb = r.bb();
            let near_player = cx.scene.players().any(|e| e.alive() && !e.has(Ent::SPECTATOR) && e.dist_sqr([xt as f64, yt as f64, zt as f64]) < 49.0);
            let blocked = cx.scene.touching(&bb).any(|e| e.living() && !e.has(Ent::SPECTATOR));
            if near_player || blocked || super::super::view::has_collision(cx.view, &bb) || super::super::motion::contains_liquid(cx.view, &bb) {
                continue;
            }
            r.target = Some(target);
            let b = r.b;
            b.finalize_spawn(&mut r, cx, &mut Group::default());
            let had = m.attrs.modifier(attr::SPAWN_REINFORCEMENTS, CALLER_CHARGE).map_or(0.0, |x| x.amount);
            m.attrs.set_modifier(attr::SPAWN_REINFORCEMENTS, CALLER_CHARGE, had - 0.05, 0);
            r.attrs.set_modifier(attr::SPAWN_REINFORCEMENTS, CALLEE_CHARGE, -0.05f32 as f64, 0);
            cx.push(Action::Spawn(Spawned(Box::new(r))));
            break;
        }
    }
}

/// `isWearingFreezeImmuneWearables`: any armour piece in `#freeze_immune_wearables`.
pub(super) fn wears_freeze_immune(m: &Mob) -> bool {
    let Some(tag) = crate::data::items::tags().item("freeze_immune_wearables") else { return false };
    [slot::HEAD, slot::CHEST, slot::LEGS, slot::FEET, slot::BODY].iter().any(|&s| !m.equipment[s].is_empty() && tag.contains(m.equipment[s].id))
}

impl Behavior for Zombie {
    fn create(&self, m: &mut Mob) {
        state(m);
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.goals.add(8, LookAtPlayer::new(LookTarget::Player, 8.0));
        m.ai.goals.add(8, RandomLookAround::new());
        m.ai.goals.add(3, MeleeAttack::new(1.0, false).zombie_arms());
        m.ai.goals.add(7, RandomStroll::avoiding_water(1.0));
        m.ai.targets.add(1, HurtByTarget::new().alert_others_except(|t| t == ty::ZOMBIFIED_PIGLIN));
        m.ai.targets.add(2, NearestAttackableTarget::players(true));
        m.ai.targets.add(3, NearestAttackableTarget::of(villager, false));
        m.ai.targets.add(3, NearestAttackableTarget::of(iron_golem, true));
        m.ai.targets.add(5, NearestAttackableTarget::of(baby_turtle_on_land, true).interval(10));
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        spawn::finalize_base(m, cx, group);
        let local = difficulty::at(cx, m.block_pos());
        let special = local.special();
        let reason = m.spawn_reason;
        if reason != SpawnReason::Conversion {
            m.can_pick_up_loot = m.rng.float() < 0.55 * special;
        }
        zombie_group(m, group);
        if group.baby {
            set_baby(m, true);
            if group.flag {
                chicken_jockey(m, cx);
            }
        }
        let doors = m.rng.float() < special * 0.1;
        set_can_break_doors(m, doors);
        if reason != SpawnReason::Conversion {
            populate_equipment(m, cx, &local);
            difficulty::populate_enchantments(m, &local);
        }
        if m.equipment[slot::HEAD].is_empty() && halloween() && m.rng.float() < 0.25 {
            let head = if m.rng.float() < 0.1 { "jack_o_lantern" } else { "carved_pumpkin" };
            difficulty::equip(m, slot::HEAD, head);
            m.drop_chances[slot::HEAD] = 0.0;
        }
        handle_attributes(m, special, reason);
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        if m.is_baby() { (0.49, 0.98, if self.husk { 0.825 } else { 0.775 }) } else { (m.t.width, m.t.height, m.t.eye) }
    }
    fn seat(&self, m: &Mob, index: usize) -> [f64; 3] {
        // BABY_DIMENSIONS: 0.49 x 0.98 with the default seat on top.
        if m.is_baby() { super::super::ride::rotate([0.0, 0.98 * m.scale(), 0.0], m.yaw) } else { super::super::ride::default_seat(m, index) }
    }
    fn vehicle_point(&self, m: &Mob, _vehicle_width: f64) -> [f64; 3] {
        if m.is_baby() { super::super::ride::rotate([0.0, 0.1875 * m.scale(), 0.0], m.yaw) } else { super::super::ride::default_vehicle_point(m) }
    }
    fn after_hurt(&self, m: &mut Mob, cx: &mut Cx, d: &Damage, _amount: f32) {
        self.reinforce(m, cx, d);
    }
    fn do_hurt_target(&self, m: &mut Mob, cx: &mut Cx, target: i32) {
        let eff = difficulty::at(cx, m.block_pos()).effective;
        let mut on_hit = OnHit::default();
        let empty_hand = m.equipment[slot::MAINHAND].is_empty();
        if empty_hand && m.on_fire() && m.rng.float() < eff * 0.3 {
            on_hit.ignite = 2 * eff as i32 * 20;
        }
        if self.husk && empty_hand && cx.scene.get(target).is_some_and(|e| e.living()) {
            on_hit.effect = Some(Effect::new(crate::game::effect::HUNGER, 140 * eff as i32, 0));
        }
        combat::do_hurt_target_then(m, cx, target, on_hit);
    }
    fn xp_reward(&self, m: &mut Mob, _cx: &mut Cx) -> i32 {
        // getBaseExperienceReward: babies are worth 2.5 times as much (kept on the mob, as vanilla).
        if m.is_baby() {
            m.xp_reward = (m.xp_reward as f64 * 2.5) as i32;
        }
        super::equipment_xp(m)
    }
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        self.tick_conversions(m, cx);
    }
    fn save(&self, m: &Mob, c: &mut crate::nbt::Compound) {
        use crate::nbt::Tag;
        c.insert("IsBaby", Tag::Byte(m.is_baby() as i8));
        c.insert("CanBreakDoors", Tag::Byte(can_break_doors(m) as i8));
        if let Kind::Zombie { drown, freeze, .. } = &m.kind {
            for (a, flag, time_tag, conv_tag, afflicted) in [
                (drown, meta::ZOMBIE_DROWNED_CONVERSION, "InWaterTime", "DrownedConversionTime", m.under_water()),
                (freeze, meta::ZOMBIE_FROSTBITE_CONVERSION, "FreezingTime", "FrostbiteConversionTime", m.in_powder_snow && !wears_freeze_immune(m)),
            ] {
                c.insert(conv_tag, Tag::Int(if m.data.bool(flag) { a.conversion } else { -1 }));
                c.insert(time_tag, Tag::Int(if afflicted { a.time } else { -1 }));
            }
        }
    }
    fn load(&self, m: &mut Mob, c: &crate::nbt::Compound) {
        set_baby(m, c.int("IsBaby").unwrap_or(0) != 0);
        set_can_break_doors(m, c.int("CanBreakDoors").unwrap_or(0) != 0);
        for (freezing, flag, time_tag, conv_tag) in [
            (false, meta::ZOMBIE_DROWNED_CONVERSION, "InWaterTime", "DrownedConversionTime"),
            (true, meta::ZOMBIE_FROSTBITE_CONVERSION, "FreezingTime", "FrostbiteConversionTime"),
        ] {
            let time = c.int(time_tag).unwrap_or(0) as i32;
            let conv = c.int(conv_tag).unwrap_or(-1) as i32;
            let a = if freezing { state(m).2 } else { state(m).1 };
            a.time = time;
            if conv != -1 {
                a.conversion = conv;
            }
            m.data.set_bool(flag, conv != -1);
        }
    }
}

/// `Zombie.populateDefaultEquipmentSlots`: armour, then rarely (5% on hard, else 1%) an iron
/// sword, spear or (most often) shovel.
fn populate_equipment(m: &mut Mob, cx: &Cx, local: &Local) {
    difficulty::populate_armor(m, cx, local);
    let chance = if cx.difficulty == Difficulty::Hard { 0.05 } else { 0.01 };
    if m.rng.float() < chance {
        let weapon = match m.rng.int(6) {
            0 => "iron_sword",
            1 => "iron_spear",
            _ => "iron_shovel",
        };
        difficulty::equip(m, slot::MAINHAND, weapon);
    }
}

/// `SpecialDates.isHalloween`: October 20 to November 3.
pub(super) fn halloween() -> bool {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86400) as i64;
    let (_, month, day) = civil_from_days(days);
    (month == 10 && day >= 20) || (month == 11 && day <= 3)
}

/// Days since 1970-01-01 to (year, month, day) in UTC (Howard Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20746), (2026, 10, 20));
        assert_eq!(civil_from_days(20761), (2026, 11, 4));
    }
}
