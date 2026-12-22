//! Llamas and trader llamas (vanilla `Llama`, `TraderLlama`, `LlamaFollowCaravanGoal`).
//!
//! To vanilla a llama is a chested horse (`horse`) nobody steers: it is ridden, tamed and
//! given a chest, whose size is its strength, like one, but wears a carpet, never rears,
//! spits at what hurts it and at wolves, and falls in behind a llama on a lead: a caravan.
//!
//! Trader llamas are the two a wandering trader brings on leads. They leave with it: while it
//! holds them their despawn delay is the trader's less one, and on their own it counts down
//! from 47999, unless they are tamed, held by someone else, ridden by one player, age-locked
//! or kept by a name. They stand up for the trader, and nobody rides one it still holds.

use super::animal::{self, ItemTag};
use super::horse::{self, RunAround, State};
use super::tame::{can_heal_naturally, heal_naturally};
use super::{Behavior, Interact};
use crate::game::loot::This;
use crate::game::mob::goal::{Goal, flag, reduced};
use crate::game::mob::goals::animal::{Breed, FollowParent, Tempt};
use crate::game::mob::goals::basic::{Float, LookAtPlayer, LookTarget, Panic, RandomLookAround, RandomStroll};
use crate::game::mob::goals::monster::RangedAttack;
use crate::game::mob::goals::target::{HurtByTarget, NearestAttackableTarget, TargetBase};
use crate::game::mob::goals::{Targeting, nav};
use crate::game::mob::scene::{Ent, LlamaEnt};
use crate::game::mob::spawn::{Group, finalize_base};
use crate::game::mob::types::get;
use crate::game::mob::types_gen::{base, id as ty, meta};
use crate::game::mob::{Action, Cx, Damage, Leash, Mob, SpawnReason, Spawned, combat, leash, motion, projectile as pj, ride};
use crate::game::{DamageKind, ItemStack};
use crate::goal_any;
use crate::nbt::{Compound, Tag};

/// `Llama.getMaxTemper`.
const MAX_TEMPER: i32 = 30;
/// `MAX_STRENGTH`.
const MAX_STRENGTH: i32 = 5;
/// `TraderLlama.DEFAULT_DESPAWN_DELAY`.
const DESPAWN_DELAY: i32 = 47999;
/// The coats (`Llama.Variant`) in the order of their ids.
const VARIANTS: [&str; 4] = ["creamy", "white", "brown", "gray"];

static LLAMA_FOOD: ItemTag = ItemTag::new("llama_food");
static LLAMA_TEMPT: ItemTag = ItemTag::new("llama_tempt_items");

fn tempting(i: u16) -> bool {
    LLAMA_TEMPT.has(i)
}

pub fn strength(m: &Mob) -> i32 {
    m.data.int(meta::LLAMA_STRENGTH)
}
fn set_strength(m: &mut Mob, s: i32) {
    m.data.set_int(meta::LLAMA_STRENGTH, s.clamp(1, MAX_STRENGTH));
}
fn variant(m: &Mob) -> i32 {
    m.data.int(meta::LLAMA_VARIANT)
}

/// How the other llamas see this one (`Scene.llamas`).
pub fn scene_ent(m: &Mob) -> LlamaEnt {
    LlamaEnt { id: m.id, leashed: m.leash.is_some(), head: horse::state(m).and_then(|s| s.caravan) }
}

// ----- spitting -----

/// `Llama.spit`.
fn spit(m: &mut Mob, cx: &mut Cx, target: &Ent) {
    let mut shot = pj::llama_spit(&pj::Shooter::of_mob(m), m.body_yaw, m.width() as f32);
    pj::spit_at(&mut shot, m.pos, target.pos, target.bb.max[1] - target.bb.min[1], 10.0);
    cx.push(Action::Spawn(Spawned(Box::new(shot))));
    let pitch = 1.0 + (m.rng.float() - m.rng.float()) * 0.2;
    combat::mob_sound(m, cx, "entity.llama.spit", "shoot", 1.0, pitch);
    horse::state_mut(m).spat = true;
}

/// `LlamaHurtByTargetGoal`: one spit settles it.
struct SpitBack(HurtByTarget);

impl Goal for SpitBack {
    fn flags(&self) -> u8 {
        self.0.flags()
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_use(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if std::mem::take(&mut horse::state_mut(m).spat) {
            return false;
        }
        self.0.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.start(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
    }
    goal_any!();
}

/// `LlamaAttackWolfGoal`'s prey: wolves nobody has tamed.
fn wild_wolf(_: &Mob, _: &Cx, e: &Ent) -> bool {
    e.ty == ty::WOLF && !e.has(Ent::TAME)
}
fn zombie(_: &Mob, _: &Cx, e: &Ent) -> bool {
    !e.player && e.ty != ty::ZOMBIFIED_PIGLIN && get(e.ty).is_a(base::ZOMBIE)
}
fn illager(_: &Mob, _: &Cx, e: &Ent) -> bool {
    !e.player && get(e.ty).is_a(base::ABSTRACTILLAGER)
}

/// `TraderLlamaDefendWanderingTraderGoal`: whoever hurt the trader that holds its lead.
struct DefendTrader {
    base: TargetBase,
    picked: Option<i32>,
    timestamp: u64,
}

impl DefendTrader {
    fn new() -> DefendTrader {
        DefendTrader { base: TargetBase::new(false, false), picked: None, timestamp: 0 }
    }
    fn hurt_by(m: &Mob, cx: &Cx) -> Option<(i32, u64)> {
        trader(m, cx).and_then(|t| cx.scene.get(t))?.hurt_by
    }
}

impl Goal for DefendTrader {
    fn flags(&self) -> u8 {
        flag::TARGET
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some((by, at)) = DefendTrader::hurt_by(m, cx) else { return false };
        self.picked = Some(by);
        if at == self.timestamp {
            return false;
        }
        let Some(t) = cx.scene.get(by).cloned() else { return false };
        self.base.can_attack(m, cx, &t, Targeting::combat())
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.base.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        m.set_target(self.picked);
        self.timestamp = DefendTrader::hurt_by(m, cx).map_or(self.timestamp, |h| h.1);
        self.base.start();
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.base.stop(m);
    }
    goal_any!();
}

// ----- caravans -----

/// `LlamaFollowCaravanGoal`: a llama with nobody at its lead falls in behind the last of a
/// caravan, or behind a llama on a lead, and keeps two blocks behind it. Who walks behind a
/// llama is read off those that follow it (`Scene::llama_tail`), never stored on it.
struct Caravan {
    speed: f64,
    patience: i32,
}

impl Caravan {
    /// `firstIsLeashed`: somebody leads the first of the caravan, at most ten llamas ahead.
    fn led(cx: &Cx, head: Option<i32>, mut counter: i32) -> bool {
        let mut head = head;
        while counter <= 8 {
            let Some(l) = head.and_then(|h| cx.scene.llama(h)) else { return false };
            if l.leashed {
                return true;
            }
            head = l.head;
            counter += 1;
        }
        false
    }
}

impl Goal for Caravan {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.leash.is_some() || horse::state(m).is_some_and(|s| s.caravan.is_some()) {
            return false;
        }
        let area = m.bb().inflate(9.0, 4.0, 9.0);
        let near: Vec<(f64, LlamaEnt)> = cx
            .scene
            .near(&area)
            .filter(|e| e.id != m.id && e.bb.intersects(&area))
            .filter_map(|e| Some((m.dist_sqr(e.pos), *cx.scene.llama(e.id)?)))
            .filter(|(_, l)| !cx.scene.llama_tail(l.id))
            .collect();
        // The last of a caravan first, else one on a lead.
        let closest = |joins: fn(&LlamaEnt) -> bool| near.iter().filter(|(_, l)| joins(l)).copied().min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((d2, l)) = closest(|l| l.head.is_some()).or_else(|| closest(|l| l.leashed)) else { return false };
        if d2 < 4.0 || (!l.leashed && !Caravan::led(cx, l.head, 1)) {
            return false;
        }
        horse::state_mut(m).caravan = Some(l.id);
        true
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let head = horse::state(m).and_then(|s| s.caravan);
        let Some(h) = head.and_then(|h| cx.scene.get(h)).filter(|e| e.alive()) else { return false };
        if !Caravan::led(cx, head, 0) {
            return false;
        }
        if m.dist_sqr(h.pos) > 676.0 {
            if self.speed <= 3.0 {
                self.speed *= 1.2;
                self.patience = reduced(40);
                return true;
            }
            if self.patience == 0 {
                return false;
            }
        }
        self.patience = (self.patience - 1).max(0);
        true
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        horse::state_mut(m).caravan = None;
        self.speed = 2.1;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if matches!(m.leash, Some(Leash::Tied(..))) {
            return;
        }
        let Some(h) = horse::state(m).and_then(|s| s.caravan).and_then(|h| cx.scene.get(h)) else { return };
        let d = [h.pos[0] - m.pos[0], h.pos[1] - m.pos[1], h.pos[2] - m.pos[2]];
        let far = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        // (`distanceTo` is a float.)
        let step = ((far as f32) as f64 - 2.0).max(0.0);
        let k = if far < 1.0e-5_f32 as f64 { 0.0 } else { step / far };
        let to = [m.pos[0] + d[0] * k, m.pos[1] + d[1] * k, m.pos[2] + d[2] * k];
        let speed = self.speed;
        nav(m, |n, m| n.move_to(m, cx, to, speed));
    }
    goal_any!();
}

// ----- feeding -----

/// `Llama.handleEating` for `fedFood`: only wheat and hay.
fn fed(m: &mut Mob, cx: &mut Cx, player: &Ent, item: &ItemStack) -> Interact {
    let (grow, temper, heal) = match item.info().name {
        "wheat" => (10, 3, 2.0),
        "hay_block" => (90, 6, 10.0),
        _ => (0, 0, 0.0),
    };
    let mut used = false;
    if temper == 6 && horse::is_tamed(m) && m.baby_age == 0 && m.in_love <= 0 {
        used = true;
        animal::set_in_love(m, cx, Some(player.uuid));
    }
    if heal > 0.0 && can_heal_naturally(m) {
        heal_naturally(m, heal);
        used = true;
    }
    if m.is_baby() && grow > 0 && !animal::age_locked(m) {
        animal::age_up(m, grow, false);
        used = true;
    }
    if temper > 0 && (used || !horse::is_tamed(m)) && horse::state(m).map_or(0, |s| s.temper) < MAX_TEMPER {
        horse::modify_temper(m, temper, MAX_TEMPER);
        used = true;
    }
    if !used {
        return Interact::Pass;
    }
    let pitch = 1.0 + (m.rng.float() - m.rng.float()) * 0.2;
    combat::mob_sound(m, cx, "entity.llama.eat", "eat", 1.0, pitch);
    Interact::Consume(animal::use_item(item, player))
}

// ----- the trader's -----

/// The wandering trader holding its lead, if one does (`isLeashedToWanderingTrader`).
fn trader(m: &Mob, cx: &Cx) -> Option<i32> {
    let h = m.leash.as_ref().and_then(|l| l.holder())?;
    cx.scene.trader_despawn_delay(h).map(|_| h)
}

/// `maybeDespawn` with `canDespawn`.
fn maybe_despawn(m: &mut Mob, cx: &mut Cx) {
    let held_by_trader = trader(m, cx);
    let held_by_other = m.leash.is_some() && held_by_trader.is_none();
    let one_player_rider = m.passengers.len() == 1 && m.passengers.first().is_some_and(|&p| cx.scene.get(p).is_some_and(|e| e.player));
    let age_locked = m.data.bool(meta::AGEABLE_MOB_AGE_LOCKED);
    if horse::is_tamed(m) || held_by_other || one_player_rider || age_locked || m.persistent {
        return;
    }
    let s = horse::state_mut(m);
    s.despawn_delay = held_by_trader.and_then(|t| cx.scene.trader_despawn_delay(t)).unwrap_or(s.despawn_delay) - 1;
    if s.despawn_delay <= 0 {
        // `removeLeash`, then `discard`: the lead goes with it.
        leash::drop(m, cx, false);
        m.removed = true;
    }
}

pub struct Llama;
pub static LLAMA: Llama = Llama;

impl Behavior for Llama {
    fn create(&self, m: &mut Mob) {
        *horse::state_mut(m) = State { despawn_delay: DESPAWN_DELAY, ..State::default() };
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.nav.required_len = 40.0;
        let float = Float::new(m);
        m.ai.goals.add(0, float);
        m.ai.goals.add(1, RunAround::new(1.2, MAX_TEMPER));
        m.ai.goals.add(2, Caravan { speed: 2.1_f32 as f64, patience: 0 });
        m.ai.goals.add(3, RangedAttack::new(1.25, 40, 40, 20.0));
        m.ai.goals.add(3, Panic::new(1.2));
        m.ai.goals.add(4, Breed::new(1.0));
        m.ai.goals.add(5, Tempt::new(1.25, tempting, false));
        m.ai.goals.add(6, FollowParent::new(1.0));
        m.ai.goals.add(7, RandomStroll::avoiding_water(0.7));
        m.ai.goals.add(8, LookAtPlayer::new(LookTarget::Player, 6.0));
        m.ai.goals.add(9, RandomLookAround::new());
        m.ai.targets.add(1, SpitBack(HurtByTarget::new()));
        m.ai.targets.add(2, NearestAttackableTarget::of(wild_wolf, false).must_reach().interval(16).range_scale(0.25));
        if m.ty == ty::TRADER_LLAMA {
            m.ai.goals.add(1, Panic::new(2.0));
            m.ai.targets.add(1, DefendTrader::new());
            m.ai.targets.add(2, NearestAttackableTarget::of(zombie, true));
            m.ai.targets.add(2, NearestAttackableTarget::of(illager, true));
        }
    }
    /// `Llama.finalizeSpawn`: a random strength, and one coat for the whole group. (One the
    /// trader brings is grown.)
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if m.ty == ty::TRADER_LLAMA && m.spawn_reason == SpawnReason::Event {
            m.set_baby_age(0);
        }
        let most = if m.rng.float() < 0.04 { 5 } else { 3 };
        let strength = 1 + m.rng.int(most);
        set_strength(m, strength);
        if !group.started {
            *group = Group { variant: m.rng.int(VARIANTS.len() as i32), ..Group::ageable(true, 0.05) };
        }
        m.data.set_int(meta::LLAMA_VARIANT, group.variant);
        horse::randomize(m);
        finalize_base(m, cx, group);
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        let s = if m.is_baby() { 0.5 } else { 1.0 };
        (m.t.width * s, m.t.height * s, m.t.eye * s)
    }

    // ----- riding -----

    fn seat(&self, m: &Mob, _index: usize) -> [f64; 3] {
        let p = if m.is_baby() { [0.0, (m.t.height - 0.25) as f64 * 0.5, -0.3_f32 as f64 * 0.5] } else { m.t.passenger[0].map(|v| v as f64) };
        ride::rotate(p.map(|v| v * m.scale()), m.yaw)
    }
    fn dismount_to(&self, m: &Mob, v: &dyn super::super::BlockView, _yaw: f32, width: f64, poses: &[(f64, f64, i32)]) -> Option<([f64; 3], Option<i32>)> {
        Some(horse::dismount(m, v, width, poses))
    }

    // ----- movement -----

    fn pushable(&self, m: &Mob) -> bool {
        m.passengers.is_empty()
    }
    fn climbing(&self, _m: &Mob) -> Option<bool> {
        Some(false)
    }
    fn immobile(&self, m: &Mob) -> bool {
        m.health <= 0.0 || horse::is_eating(m)
    }
    fn step_sound(&self, m: &mut Mob, cx: &mut Cx, _pos: [i32; 3], state: u16) {
        cx.push(super::steps::step(m, "entity.llama.step", 0.15, 1.0, state));
    }
    /// `Llama.causeFallDamage`: it lands well from less than six blocks.
    fn cause_fall_damage(&self, m: &mut Mob, cx: &mut Cx, fd: f64, modifier: f32, kind: DamageKind) -> bool {
        let dmg = motion::fall_damage(m, fd, modifier);
        if dmg > 0 {
            if fd >= 6.0 {
                combat::hurt(m, cx, Damage::of(kind), dmg as f32);
                motion::propagate_fall(m, cx, fd, modifier, kind);
            }
            motion::block_fall_sound(m, cx);
        }
        true
    }

    // ----- sounds -----

    fn sound_volume(&self, _m: &Mob) -> f32 {
        0.8
    }
    fn ambient_sound(&self, _m: &mut Mob) -> (&'static str, &'static str) {
        ("entity.llama.ambient", "ambient")
    }
    fn hurt_sound(&self, _m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        ("entity.llama.hurt", "hurt")
    }
    fn death_sound(&self, _m: &Mob) -> (&'static str, &'static str) {
        ("entity.llama.death", "death")
    }

    // ----- fighting, damage and gear -----

    fn perform_ranged_attack(&self, m: &mut Mob, cx: &mut Cx, target: i32, _power: f32) {
        if let Some(t) = cx.scene.get(target).cloned() {
            spit(m, cx, &t);
        }
    }
    fn drop_belongings(&self, m: &mut Mob, cx: &mut Cx) {
        horse::drop_chest(m, cx);
    }
    fn can_use_slot(&self, _m: &Mob, _s: usize) -> bool {
        true
    }
    fn leash_pulled(&self, m: &mut Mob, _cx: &mut Cx) {
        horse::set_eating(m, false);
    }

    // ----- ticking -----

    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        horse::ai_step(m, cx, false);
        if m.ty == ty::TRADER_LLAMA {
            maybe_despawn(m, cx);
        }
    }
    fn tick(&self, m: &mut Mob, _cx: &mut Cx) {
        horse::tick(m);
    }

    // ----- players and young -----

    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        horse::mount_interact(m, cx, player, item, fed)
    }
    /// `TraderLlama.doPlayerRide`: not while the trader holds its lead.
    fn takes_riders(&self, m: &Mob, cx: &Cx) -> bool {
        m.ty != ty::TRADER_LLAMA || trader(m, cx).is_none()
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        LLAMA_FOOD.has(item.id)
    }
    fn can_fall_in_love(&self, m: &Mob) -> bool {
        m.in_love <= 0
    }
    /// `BreedGoal` looks for animals of its own animal's class: a trader llama is a llama, but a
    /// llama is no trader llama. So a trader's llama never goes to a plain one; the plain one
    /// goes to it, and theirs is a plain young one.
    fn can_mate(&self, m: &Mob, partner: &Ent) -> bool {
        let class = partner.ty == ty::TRADER_LLAMA || partner.ty == ty::LLAMA && m.ty == ty::LLAMA;
        partner.id != m.id && class && horse::can_parent(m) && partner.has(Ent::CAN_PARENT)
    }
    fn offspring(&self, a: &mut Mob, b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        let mut c = Mob::new(a.ty, 0, a.pos, SpawnReason::Breeding);
        c.persistent = a.ty == ty::TRADER_LLAMA;
        horse::inherit(a, b, &mut c);
        let (theirs, coat) = b.map_or((strength(a), variant(a)), |b| (strength(b), variant(b)));
        let mut s = a.rng.int(strength(a).max(theirs)) + 1;
        if a.rng.float() < 0.03 {
            s += 1;
        }
        set_strength(&mut c, s);
        let v = if a.rng.bool() { variant(a) } else { coat };
        c.data.set_int(meta::LLAMA_VARIANT, v);
        Some(c)
    }
    fn loot_this(&self, m: &Mob, t: &mut This) {
        t.components.push(("llama/variant".to_string(), VARIANTS[variant(m) as usize % VARIANTS.len()].to_string()));
    }

    // ----- saving -----

    fn save(&self, m: &Mob, c: &mut Compound) {
        horse::save(m, c);
        c.insert("Variant", Tag::Int(variant(m)));
        c.insert("Strength", Tag::Int(strength(m)));
        if m.ty == ty::TRADER_LLAMA {
            c.insert("DespawnDelay", Tag::Int(horse::state(m).map_or(DESPAWN_DELAY, |s| s.despawn_delay)));
        }
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        set_strength(m, c.int("Strength").unwrap_or(0) as i32);
        horse::load(m, c);
        m.data.set_int(meta::LLAMA_VARIANT, (c.int("Variant").unwrap_or(0) as i32).clamp(0, VARIANTS.len() as i32 - 1));
        horse::state_mut(m).despawn_delay = c.int("DespawnDelay").map_or(DESPAWN_DELAY, |d| d as i32);
    }
}
