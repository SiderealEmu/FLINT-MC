//! Zombies and their kin (vanilla `Zombie`, `Husk`, `ZombieVillager`, `ZombifiedPiglin`,
//! `Drowned`, `ZombieAttackGoal`): they hunt players, villagers, iron golems and baby turtles,
//! burn in daylight, call reinforcements on hard difficulty, set targets on fire while burning
//! (husks give hunger instead), spawn with armour and weapons by local difficulty, turn into
//! drowned after a minute under water (husks into zombies) or into frostbites in powder snow,
//! and turn the villagers they kill into zombie villagers. Zombie villagers are in
//! `zombie_villager.rs`, zombified piglins in `zombified_piglin.rs`, drowned in `drowned.rs`,
//! frostbites in `frostbite.rs`.
//!
//! On hard difficulty some break doors down (`goals/door.rs`); at night they walk through
//! villages, and they stamp on turtle eggs (`goals/zombie.rs`). With a spear in hand they
//! charge (`goals/spear.rs`).

use crate::game::mob::scene::Kinds;
use super::super::blocks::PathType;
use super::super::difficulty::{self, Local};
use super::super::goals::basic::{LookAtPlayer, LookTarget, RandomLookAround, RandomStroll};
use super::super::goal::Goal;
use super::super::goals::combat::MeleeAttack;
use super::super::goals::door::BreakDoor;
use super::super::goals::spear::SpearUse;
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget};
use super::super::goals::zombie::{AttackTurtleEgg, MoveThroughVillage};
use super::super::scene::Ent;
use super::super::spawn::{self, Group};
use super::super::types_gen::{attr, base, id as ty, meta};
use super::super::{Action, Cx, Damage, Difficulty, Mob, OnHit, SpawnReason, Spawned, combat, convert, own, pickup, slot};
use super::animal::ItemTag;
use super::{Behavior, Kind};
use crate::game::ItemStack;
use crate::game::collide::Who;
use crate::game::effect::Effect;
use crate::goal_any;

/// The drowning or freezing countdown of a `ConversionTracker`.
#[derive(Clone, Copy, Debug)]
pub struct Affliction {
    /// Ticks afflicted so far (-1 after it stopped).
    pub time: i32,
    /// Ticks left of the conversion once it started.
    pub conversion: i32,
    /// Told to turn by Bedrock's `/event`: it goes on where nothing afflicts it, too.
    pub told: bool,
}

impl Default for Affliction {
    fn default() -> Affliction {
        Affliction { time: 0, conversion: 0, told: false }
    }
}

/// Which zombie class a `Zombie` behaves as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum V {
    Zombie,
    Husk,
    Drowned,
    Villager,
    Piglin,
    Frostbite,
}

/// Vanilla `Zombie` and its subclasses.
pub struct Zombie {
    pub v: V,
}
pub static ZOMBIE: Zombie = Zombie { v: V::Zombie };
pub static HUSK: Zombie = Zombie { v: V::Husk };
pub static DROWNED: Zombie = Zombie { v: V::Drowned };
pub static ZOMBIE_VILLAGER: Zombie = Zombie { v: V::Villager };
pub static ZOMBIFIED_PIGLIN: Zombie = Zombie { v: V::Piglin };
pub static FROSTBITE: Zombie = Zombie { v: V::Frostbite };

/// What a zombie subclass keeps besides the zombie state.
#[derive(Clone, Debug, Default)]
pub enum Extra {
    #[default]
    None,
    Villager(Box<super::zombie_villager::State>),
    Piglin(super::zombified_piglin::State),
    Drowned(super::drowned::State),
    Frostbite(super::frostbite::State),
}

const BABY_SPEED: &str = "minecraft:baby";
const CALLER_CHARGE: &str = "minecraft:reinforcement_caller_charge";
const CALLEE_CHARGE: &str = "minecraft:reinforcement_callee_charge";
const LEADER_BONUS: &str = "minecraft:leader_zombie_bonus";
const RANDOM_BONUS: &str = "minecraft:zombie_random_spawn_bonus";

fn state(m: &mut Mob) -> (&mut bool, &mut Affliction, &mut Affliction) {
    if !matches!(m.kind, Kind::Zombie { .. }) {
        m.kind = Kind::Zombie { doors: false, drown: Affliction::default(), freeze: Affliction::default(), x: Extra::None };
    }
    match &mut m.kind {
        Kind::Zombie { doors, drown, freeze, .. } => (doors, drown, freeze),
        _ => unreachable!(),
    }
}

/// The subclass state (made by the subclass's `create`).
pub fn extra(m: &mut Mob) -> &mut Extra {
    state(m);
    match &mut m.kind {
        Kind::Zombie { x, .. } => x,
        _ => unreachable!(),
    }
}

/// `Zombie.setBaby`: the data flag and the baby speed bonus (+50% of the base speed).
pub fn set_baby(m: &mut Mob, baby: bool) {
    m.baby_age = if baby { -1 } else { 0 };
    m.data.set_bool(meta::ZOMBIE_BABY, baby);
    m.attrs.touch(attr::MOVEMENT_SPEED);
    m.attrs.remove_modifier(attr::MOVEMENT_SPEED, BABY_SPEED);
    if baby {
        m.attrs.set_transient(attr::MOVEMENT_SPEED, BABY_SPEED, 0.5, 1);
    }
}

pub fn can_break_doors(m: &Mob) -> bool {
    matches!(m.kind, Kind::Zombie { doors: true, .. })
}

/// `Zombie.setCanBreakDoors`: whether it plans paths through doors goes with it (the goal
/// itself, `ZombieBreakDoor`, looks at the flag).
pub fn set_can_break_doors(m: &mut Mob, on: bool) {
    if can_break_doors(m) != on {
        *state(m).0 = on;
        m.ai.nav.can_open_doors = on;
    }
}

/// The `BreakDoorGoal` of a zombie that can break doors, on Hard.
#[derive(Clone)]
struct ZombieBreakDoor(BreakDoor);

impl Goal for ZombieBreakDoor {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        can_break_doors(m) && self.0.can_use(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        can_break_doors(m) && self.0.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.start(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.tick(m, cx);
    }
    goal_any!();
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
        m.finalize_other(&mut c, cx, &mut Group::default());
        super::animal::set_chicken_jockey(&mut c, true);
        m.jockey = Some(super::super::Jockey::RideNew(Box::new(c)));
    }
}

/// `Zombie.handleAttributes`: random reinforcement chance (none for zombified piglins),
/// knockback resistance and follow range; 5% of the special multiplier makes a leader with
/// more health that breaks doors.
pub fn handle_attributes(m: &mut Mob, special: f32, reason: SpawnReason) {
    if m.ty == ty::ZOMBIFIED_PIGLIN {
        m.attrs.set_base(attr::SPAWN_REINFORCEMENTS, 0.0);
    } else {
        let chance = m.rng.double() * 0.1f32 as f64;
        m.attrs.set_base(attr::SPAWN_REINFORCEMENTS, chance);
    }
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

pub(super) fn villager(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    super::super::types::get(e.ty).is_a(base::ABSTRACTVILLAGER)
}
pub(super) fn iron_golem(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::IRON_GOLEM
}
pub(super) fn baby_turtle_on_land(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::TURTLE && e.has(Ent::BABY) && !e.has(Ent::IN_WATER)
}

impl Zombie {
    /// `convertsInWater` / `convertsWhenFreezing`.
    fn converts(&self, freezing: bool) -> bool {
        match self.v {
            V::Zombie | V::Husk => true,
            V::Drowned => freezing,
            V::Frostbite => !freezing,
            V::Villager | V::Piglin => false,
        }
    }

    /// `convertsToWhenDrowning` / `convertsToWhenFreezing`, the level event they play on Java
    /// and the matching Bedrock sound.
    fn conversion(&self, freezing: bool) -> (u16, i32, &'static str) {
        match (self.v, freezing) {
            (V::Husk, _) => (ty::ZOMBIE, 1041, "mob.husk.convert_to_zombie"),
            (V::Drowned, _) => (ty::ZOMBIE, 1058, "convert_to_zombie"),
            (V::Frostbite, _) => (ty::ZOMBIE, 1057, "convert_to_zombie"),
            (_, false) => (ty::DROWNED, 1040, "convert_to_drowned"),
            (_, true) => (ty::FROSTBITE, 1056, "convert_to_frostbite"),
        }
    }

    /// `ConversionTracker.tick` for drowning (600 ticks with the eyes under water, then 300)
    /// and freezing (140 ticks in powder snow without freeze-immune armour, then 300).
    fn tick_conversions(&self, m: &mut Mob, cx: &mut Cx) {
        if !m.alive() || m.no_ai || !own::turns(m) {
            return;
        }
        for freezing in [false, true] {
            if !self.converts(freezing) {
                continue;
            }
            let afflicted = if freezing { m.in_powder_snow && !wears_freeze_immune(m) } else { m.under_water() };
            let (flag, total, convert_time) =
                if freezing { (meta::ZOMBIE_FROSTBITE_CONVERSION, 140, 300) } else { (meta::ZOMBIE_DROWNED_CONVERSION, 600, 300) };
            let converting = m.data.bool(flag);
            let a = if freezing { state(m).2 } else { state(m).1 };
            let afflicted = afflicted || (converting && a.told);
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
            if done && convert::may(m, cx) {
                let (to, event, bedrock) = self.conversion(freezing);
                let mut new = convert::single(m, to, convert::Params { keep_equipment: true, preserve_loot: true });
                let special = difficulty::at(cx, new.block_pos()).special();
                handle_attributes(&mut new, special, SpawnReason::Conversion);
                if !new.silent {
                    let p = new.block_pos();
                    cx.push(Action::LevelEvent { pos: p, java: event, bedrock: 0, data: 0 });
                    cx.push(Action::Sound { java: "", bedrock, pos: new.pos, volume: 1.0, pitch: 1.0, source: 5, mob: Some((m.ty, new.is_baby())), block: 0 });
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
        let lv = spawn::Level { seed: 0, sea_level: cx.sea_level, worldgen: false };
        for _ in 0..50 {
            let mut off = || m.rng.range(7, 40) * m.rng.range(-1, 1);
            let (xt, yt, zt) = (x + off(), y + off(), z + off());
            let p = [xt, yt, zt];
            if !spawn::placement_ok(t, cx.view, p) || !spawn::check_rules(t, cx, &lv, SpawnReason::Reinforcement, p, &mut m.rng) {
                continue;
            }
            let mut r = Mob::new_of(m.ty, m.own, 0, [xt as f64, yt as f64, zt as f64], SpawnReason::Reinforcement);
            let bb = r.bb();
            let near_player = cx.scene.players().any(|e| e.alive() && !e.has(Ent::SPECTATOR) && e.dist_sqr([xt as f64, yt as f64, zt as f64]) < 49.0);
            let blocked = cx.scene.touching(&bb).any(|e| e.living() && !e.has(Ent::SPECTATOR));
            // canSpawnInLiquids: drowned may come up in water.
            let liquid = self.v != V::Drowned && super::super::motion::contains_liquid(cx.view, &bb);
            if near_player || blocked || super::super::view::has_collision_for(cx.view, &Who::mob(&r), &bb) || liquid {
                continue;
            }
            r.target = Some(target);
            own::finalize_spawn(&mut r, cx, &mut Group::default());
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
    [slot::HEAD, slot::CHEST, slot::LEGS, slot::FEET, slot::BODY].iter().any(|&s| !m.equipment[s].is_empty() && tag.contains(m.equipment[s].acts_as()))
}

static EGGS: ItemTag = ItemTag::new("eggs");
static SPEARS: ItemTag = ItemTag::new("spears");
static DROWNED_WEAPONS: ItemTag = ItemTag::new("drowned_preferred_weapons");
static FROSTBITE_WEAPONS: ItemTag = ItemTag::new("frostbite_preferred_weapons");

impl Behavior for Zombie {
    fn can_hold_item(&self, m: &Mob, item: &ItemStack) -> bool {
        // A baby riding a chicken leaves eggs lying.
        !(EGGS.has(item.id) && m.is_baby() && m.vehicle.is_some())
    }
    fn wants_to_pick_up(&self, m: &Mob, _cx: &Cx, item: &ItemStack) -> bool {
        match self.v {
            V::Piglin => self.can_hold_item(m, item),
            V::Drowned if SPEARS.has(item.id) => false,
            _ => item.info().name != "glow_ink_sac" && self.can_hold_item(m, item),
        }
    }
    fn can_replace_current_item(&self, m: &Mob, new: &ItemStack, current: &ItemStack, s: usize) -> bool {
        // A drowned never swaps its nautilus shell.
        if matches!(self.v, V::Drowned) && !current.is_empty() && current.info().name == "nautilus_shell" {
            return false;
        }
        pickup::can_replace_current_item(m, new, current, s)
    }
    fn preferred_weapon_type(&self, _m: &Mob) -> Option<&'static ItemTag> {
        match self.v {
            V::Drowned => Some(&DROWNED_WEAPONS),
            V::Frostbite => Some(&FROSTBITE_WEAPONS),
            _ => None,
        }
    }
    fn create(&self, m: &mut Mob) {
        state(m);
        match self.v {
            V::Villager => super::zombie_villager::create(m),
            V::Piglin => {
                *extra(m) = Extra::Piglin(Default::default());
                m.ai.set_malus(PathType::Lava, 8.0);
            }
            V::Drowned => super::drowned::create(m),
            V::Frostbite => super::frostbite::create(m),
            V::Zombie | V::Husk => {}
        }
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.goals.add(1, ZombieBreakDoor(BreakDoor::new(|d| d == Difficulty::Hard)));
        m.ai.goals.add(4, AttackTurtleEgg::new(1.0));
        m.ai.goals.add(8, LookAtPlayer::new(LookTarget::Player, 8.0));
        m.ai.goals.add(8, RandomLookAround::new());
        match self.v {
            V::Piglin => return super::zombified_piglin::goals(m),
            V::Drowned => return super::drowned::goals(m),
            V::Frostbite => return super::frostbite::goals(m),
            _ => {}
        }
        m.ai.goals.add(2, SpearUse::new(1.0, 1.0));
        m.ai.goals.add(3, MeleeAttack::new(1.0, false).zombie_arms());
        m.ai.goals.add(6, MoveThroughVillage::new(1.0, 4.0, can_break_doors));
        m.ai.goals.add(7, RandomStroll::avoiding_water(1.0));
        m.ai.targets.add(1, HurtByTarget::new().alert_others_except(|t| t == ty::ZOMBIFIED_PIGLIN));
        m.ai.targets.add(2, NearestAttackableTarget::players(true));
        m.ai.targets.add(3, NearestAttackableTarget::of(villager, false).only(Kinds::Is(base::ABSTRACTVILLAGER)));
        m.ai.targets.add(3, NearestAttackableTarget::of(iron_golem, true).only(Kinds::One(ty::IRON_GOLEM)));
        m.ai.targets.add(5, NearestAttackableTarget::of(baby_turtle_on_land, true).only(Kinds::One(ty::TURTLE)).interval(10));
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if self.v == V::Villager {
            super::zombie_villager::finalize_villager_type(m, cx);
        }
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
            match self.v {
                V::Piglin => golden_weapon(m),
                V::Drowned => super::drowned::populate_equipment(m),
                V::Frostbite => super::frostbite::populate_equipment(m),
                _ => populate_equipment(m, cx, &local),
            }
            difficulty::populate_enchantments(m, &local);
        }
        if m.equipment[slot::HEAD].is_empty() && halloween() && m.rng.float() < 0.25 {
            let head = if m.rng.float() < 0.1 { "jack_o_lantern" } else { "carved_pumpkin" };
            difficulty::equip(m, slot::HEAD, head);
            m.drop_chances[slot::HEAD] = 0.0;
        }
        // (With its own dice, not the land's.)
        let land = m.rng.land.take();
        handle_attributes(m, special, reason);
        m.rng.land = land;
        if self.v == V::Drowned {
            super::drowned::finalize_spawn(m, cx);
        }
        if self.v == V::Husk && reason == SpawnReason::Natural {
            super::camel::bring_camel_husk(m, cx);
        }
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn nav_kind(&self, _m: &Mob) -> super::super::nav::NavKind {
        // Drowned: AmphibiousPathNavigation.
        if self.v == V::Drowned { super::super::nav::NavKind::Amphibious } else { super::super::nav::NavKind::Ground }
    }
    fn move_tick(&self, m: &mut Mob, cx: &mut Cx) {
        if self.v == V::Drowned {
            super::drowned::move_tick(m, cx);
        }
    }
    fn travel(&self, m: &mut Mob, cx: &mut Cx, input: [f64; 3]) -> bool {
        self.v == V::Drowned && super::drowned::travel(m, cx, input)
    }
    fn update_swimming(&self, m: &mut Mob, cx: &Cx) -> bool {
        if self.v != V::Drowned {
            return false;
        }
        super::drowned::update_swimming(m, cx);
        true
    }
    fn pushed_by_fluid(&self, m: &Mob) -> bool {
        // Drowned.isPushedByFluid: not while swimming.
        self.v != V::Drowned || !m.swimming
    }
    fn perform_ranged_attack(&self, m: &mut Mob, cx: &mut Cx, target: i32, _power: f32) {
        match self.v {
            V::Drowned => super::drowned::perform_ranged_attack(m, cx, target),
            V::Frostbite => super::frostbite::perform_ranged_attack(m, cx, target),
            _ => {}
        }
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        let eye = match self.v {
            V::Husk => 0.825,
            V::Villager => 0.67,
            V::Piglin => 0.78,
            V::Zombie | V::Drowned | V::Frostbite => 0.775,
        };
        if m.is_baby() { (0.49, 0.98, eye) } else { (m.t.width, m.t.height, m.t.eye) }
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
        if self.v == V::Husk && empty_hand && cx.scene.get(target).is_some_and(|e| e.living()) {
            on_hit.effect = Some(Effect::new(crate::game::effect::HUNGER, 140 * eff as i32, 0));
        }
        if self.v == V::Frostbite {
            on_hit.effect = Some(Effect::new(crate::game::effect::FREEZING, 60, 0));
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
    fn pre_tick(&self, m: &mut Mob, cx: &mut Cx) {
        if self.v == V::Villager {
            super::zombie_villager::tick(m, cx);
        }
    }
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        if self.v == V::Piglin {
            super::zombified_piglin::custom_ai(m, cx);
        }
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &crate::game::ItemStack) -> super::Interact {
        if self.v == V::Villager {
            return super::zombie_villager::interact(m, cx, player, item);
        }
        super::Interact::Pass
    }
    fn remove_when_far_away(&self, m: &Mob, _dist_sqr: f64) -> bool {
        self.v != V::Villager || super::zombie_villager::removable(m)
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        match self.v {
            V::Piglin if super::zombified_piglin::angry(m) => ("entity.zombified_piglin.angry", "mad"),
            V::Drowned if m.in_water() => ("entity.drowned.ambient_water", "ambient.in.water"),
            _ => (super::super::types_gen::SOUNDS[m.ty as usize][0], "ambient"),
        }
    }
    fn hurt_sound(&self, m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        if self.v == V::Drowned && m.in_water() {
            return ("entity.drowned.hurt_water", "hurt.in.water");
        }
        (super::super::types_gen::SOUNDS[m.ty as usize][1], "hurt")
    }
    fn death_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        if self.v == V::Drowned && m.in_water() {
            return ("entity.drowned.death_water", "death.in.water");
        }
        (super::super::types_gen::SOUNDS[m.ty as usize][2], "death")
    }
    fn voice_pitch(&self, m: &mut Mob) -> f32 {
        // ZombieVillager.getVoicePitch: babies squeak an octave up.
        let base = match self.v {
            V::Villager if m.is_baby() => 2.0,
            _ if m.is_baby() => 1.5,
            _ => 1.0,
        };
        (m.rng.float() - m.rng.float()) * 0.2 + base
    }
    fn save(&self, m: &Mob, c: &mut crate::nbt::Compound) {
        use crate::nbt::Tag;
        c.insert("IsBaby", Tag::Byte(m.is_baby() as i8));
        c.insert("CanBreakDoors", Tag::Byte(can_break_doors(m) as i8));
        if let Kind::Zombie { drown, freeze, .. } = &m.kind {
            for (freezing, a, flag, time_tag, conv_tag, afflicted) in [
                (false, drown, meta::ZOMBIE_DROWNED_CONVERSION, "InWaterTime", "DrownedConversionTime", m.under_water()),
                (true, freeze, meta::ZOMBIE_FROSTBITE_CONVERSION, "FreezingTime", "FrostbiteConversionTime", m.in_powder_snow && !wears_freeze_immune(m)),
            ] {
                if !self.converts(freezing) {
                    continue;
                }
                c.insert(conv_tag, Tag::Int(if m.data.bool(flag) { a.conversion } else { -1 }));
                c.insert(time_tag, Tag::Int(if afflicted { a.time } else { -1 }));
            }
        }
        if self.v == V::Villager {
            super::zombie_villager::save(m, c);
        }
    }
    fn load(&self, m: &mut Mob, c: &crate::nbt::Compound) {
        set_baby(m, c.flag("IsBaby"));
        set_can_break_doors(m, c.flag("CanBreakDoors"));
        if self.v == V::Villager {
            super::zombie_villager::load(m, c);
        }
        for (freezing, flag, time_tag, conv_tag) in [
            (false, meta::ZOMBIE_DROWNED_CONVERSION, "InWaterTime", "DrownedConversionTime"),
            (true, meta::ZOMBIE_FROSTBITE_CONVERSION, "FreezingTime", "FrostbiteConversionTime"),
        ] {
            if !self.converts(freezing) {
                continue;
            }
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

/// It starts to turn, in water, powder snow or not (Bedrock's `/event`).
pub fn told_to_turn(m: &mut Mob, freezing: bool) {
    let (_, drown, freeze) = state(m);
    let a = if freezing { freeze } else { drown };
    (a.conversion, a.told) = (300, true);
    m.data.set_bool(if freezing { meta::ZOMBIE_FROSTBITE_CONVERSION } else { meta::ZOMBIE_DROWNED_CONVERSION }, true);
}

/// `ZombifiedPiglin.populateDefaultEquipmentSlots`.
pub fn golden_weapon(m: &mut Mob) {
    let weapon = if m.rng.int(20) == 0 { "golden_spear" } else { "golden_sword" };
    difficulty::equip(m, slot::MAINHAND, weapon);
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
