//! Iron golems (vanilla `IronGolem`): goals, not a brain. They guard villages: they keep to
//! them (`MoveBackToVillageGoal`, `GolemRandomStrollInVillageGoal`), go for monsters other
//! than creepers and for players the villagers hate (`DefendVillageTargetGoal`), and stay
//! angry at whoever hits them (a neutral mob). A hit throws the target up; a player can
//! mend one with iron ingots; now and then one holds out a poppy to a villager. Villagers
//! call them up themselves (sim/villagers.rs `spawn_golem_if_needed`).

use crate::game::mob::scene::Kinds;
use super::super::goal::{Goal, adjusted, flag};
use super::super::goals::basic::{LookAtPlayer, LookTarget, RandomLookAround, RandomStroll};
use super::super::goals::combat::MeleeAttack;
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget, ResetUniversalAnger};
use super::super::goals::{Targeting, nav, nav_of, pos};
use super::super::poi::Occupancy;
use super::super::scene::Ent;
use super::super::types_gen::{attr, base, id as ty, meta};
use super::super::{Action, Cx, Damage, Mob, OnHit, combat, types};
use super::tame;
use super::{Behavior, Interact, own_sound};
use crate::data::items::item_id;
use crate::game::item::ItemStack;
use crate::game::mob::brain::village::{bottom_center, section, section_closest_to_village};
use crate::goal_any;
use crate::nbt::{Compound, Tag};
use std::f64::consts::FRAC_PI_2;

/// `DATA_FLAGS_ID` bit 1: built by a player (it then never attacks players).
const PLAYER_CREATED: u8 = 1;

pub fn player_created(m: &Mob) -> bool {
    m.data.flag(meta::IRON_GOLEM_FLAGS, PLAYER_CREATED)
}

pub fn set_player_created(m: &mut Mob, on: bool) {
    m.data.set_flag(meta::IRON_GOLEM_FLAGS, PLAYER_CREATED, on);
}

/// `Crackiness.GOLEM.byFraction`: 0 none, 1 low, 2 medium, 3 high, by health left.
fn crackiness(m: &Mob) -> u8 {
    let f = m.health / m.max_health();
    if f < 0.25 {
        3
    } else if f < 0.5 {
        2
    } else if f < 0.75 {
        1
    } else {
        0
    }
}

fn enemy(e: &Ent) -> bool {
    types::get(e.ty).is_a(base::ENEMY)
}

/// The `Mob` target goal's selector: monsters, but not creepers.
fn monster(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    enemy(e) && e.ty != ty::CREEPER
}

fn angry_at(m: &Mob, cx: &Cx, e: &Ent) -> bool {
    tame::is_angry_at(m, cx, e)
}

/// `MoveBackToVillageGoal.canUse`'s own test: only outside a village.
fn outside_village(m: &Mob, cx: &Cx) -> bool {
    !cx.poi.is_village(m.block_pos())
}

/// `MoveBackToVillageGoal.getPosition`: towards the nearest village section within two,
/// if any is nearer than this one.
fn back_to_village(m: &mut Mob, cx: &Cx) -> Option<[f64; 3]> {
    let here = section(m.block_pos());
    let best = section_closest_to_village(cx, here, 2);
    if best == here {
        return None;
    }
    let center = [best[0] * 16 + 8, best[1] * 16 + 8, best[2] * 16 + 8];
    pos::default_towards(m, cx, 10, 7, bottom_center(center), FRAC_PI_2)
}

/// `GolemRandomStrollInVillageGoal.getPosition`: three times in ten anywhere; else towards
/// a villager that wants a golem or a claimed point of interest in a village section
/// nearby (which one first by a second roll), and anywhere when neither turns one up.
/// Vanilla rolls with the level's random; this golem rolls its own.
fn stroll_in_village(m: &mut Mob, cx: &Cx) -> Option<[f64; 3]> {
    let f = m.rng.float();
    if m.rng.float() < 0.3 {
        return pos::land_pos(m, cx, 10, 7);
    }
    let p = if f < 0.7 {
        towards_villager_wanting_golem(m, cx).or_else(|| towards_poi(m, cx))
    } else {
        towards_poi(m, cx).or_else(|| towards_villager_wanting_golem(m, cx))
    };
    p.or_else(|| pos::land_pos(m, cx, 10, 7))
}

fn towards_villager_wanting_golem(m: &mut Mob, cx: &Cx) -> Option<[f64; 3]> {
    let area = m.bb().inflate(32.0, 32.0, 32.0);
    let list: Vec<[f64; 3]> = cx
        .scene
        .near_of(&area, Kinds::One(ty::VILLAGER))
        .filter(|e| e.ty == ty::VILLAGER && e.bb.intersects(&area) && cx.scene.villager(e.id).is_some_and(|v| v.wants_golem))
        .map(|e| e.pos)
        .collect();
    if list.is_empty() {
        return None;
    }
    let to = list[m.rng.int(list.len() as i32) as usize];
    pos::land_towards(m, cx, 10, 7, to)
}

fn towards_poi(m: &mut Mob, cx: &Cx) -> Option<[f64; 3]> {
    // `getRandomVillageSection`: the sections within two (x fastest, then y, then z) that
    // are part of a village.
    let here = section(m.block_pos());
    let mut sections = Vec::new();
    for z in -2..=2 {
        for y in -2..=2 {
            for x in -2..=2 {
                let s = [here[0] + x, here[1] + y, here[2] + z];
                if cx.poi.sections_to_village(s) == 0 {
                    sections.push(s);
                }
            }
        }
    }
    if sections.is_empty() {
        return None;
    }
    let s = sections[m.rng.int(sections.len() as i32) as usize];
    // `getRandomPoiWithinSection`: any claimed point of interest within 8 of its centre.
    let center = [s[0] * 16 + 8, s[1] * 16 + 8, s[2] * 16 + 8];
    let pois: Vec<[i32; 3]> = cx.poi.in_range(|_| true, center, 8, Occupancy::IsOccupied).map(|r| r.pos).collect();
    if pois.is_empty() {
        return None;
    }
    let p = pois[m.rng.int(pois.len() as i32) as usize];
    pos::land_towards(m, cx, 10, 7, bottom_center(p))
}

/// `MoveTowardsTargetGoal`: walk towards the target while it is within `within` blocks.
#[derive(Clone)]
pub struct MoveTowardsTarget {
    speed: f64,
    within: f64,
    target: Option<i32>,
    wanted: [f64; 3],
}

impl MoveTowardsTarget {
    pub fn new(speed: f64, within: f32) -> MoveTowardsTarget {
        MoveTowardsTarget { speed, within: within as f64, target: None, wanted: [0.0; 3] }
    }
}

impl Goal for MoveTowardsTarget {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.target = m.target;
        let Some(t) = m.target.and_then(|id| cx.scene.get(id)) else { return false };
        if t.dist_sqr(m.pos) > self.within * self.within {
            return false;
        }
        let to = t.pos;
        let Some(p) = pos::default_towards(m, cx, 16, 7, to, FRAC_PI_2) else { return false };
        self.wanted = p;
        true
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(t) = self.target.and_then(|id| cx.scene.get(id)) else { return false };
        !nav_of(m).done() && t.alive() && t.dist_sqr(m.pos) < self.within * self.within
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let (w, s) = (self.wanted, self.speed);
        nav(m, |n, m| n.move_to(m, cx, w, s));
    }
    fn stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.target = None;
    }
    goal_any!();
}

/// `OfferFlowerGoal`: on a bright day, once in a long while (1 in 8000 tries), hold out a
/// poppy to the nearest villager or copper golem within 6 blocks for 20 seconds. A copper
/// golem then wears it on its antenna.
#[derive(Clone)]
pub struct OfferFlower {
    to: Option<i32>,
    ticks: i32,
}

impl OfferFlower {
    pub fn new() -> OfferFlower {
        OfferFlower { to: None, ticks: 0 }
    }
}

impl Goal for OfferFlower {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !cx.is_bright_outside() || m.rng.int(8000) != 0 {
            return false;
        }
        let area = m.bb().inflate(6.0, 2.0, 6.0);
        let cond = Targeting::non_combat().range(6.0);
        let mut cands: Vec<(f64, Ent)> = cx
            .scene
            .near(&area)
            .filter(|e| types::is(e.ty, "candidate_for_iron_golem_gift") && e.bb.intersects(&area))
            .map(|e| (e.dist_sqr(m.pos), e.clone()))
            .collect();
        cands.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.to = cands.into_iter().find(|(_, e)| cond.test(m, cx, e)).map(|(_, e)| e.id);
        self.to.is_some()
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        self.ticks > 0
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.ticks = adjusted(self, 400);
        offer_flower(m, cx, true);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        offer_flower(m, cx, false);
        let to = self.to.take().filter(|_| self.ticks == 0);
        let area = m.bb().inflate(6.0, 2.0, 6.0);
        if let Some(e) = to.and_then(|id| cx.scene.get(id)).filter(|e| types::is(e.ty, "accepts_iron_golem_gift") && e.bb.intersects(&area)) {
            let to = e.id;
            cx.push(Action::GolemGift { to });
        }
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let Some(e) = self.to.and_then(|id| cx.scene.get(id)) {
            let eye = e.eye();
            m.ai.look.set_with(eye, 30.0, 30.0);
        }
        self.ticks -= 1;
    }
    goal_any!();
}

/// `IronGolem.offerFlower`: entity event 11 (the poppy shows) or 34 (it goes away).
fn offer_flower(m: &mut Mob, cx: &mut Cx, offer: bool) {
    cx.push(Action::EntityEvent { id: m.id, event: if offer { 11 } else { 34 } });
}

/// `DefendVillageTargetGoal`: a player within 10 blocks (8 up or down) whom a villager
/// there hates (reputation -100 or less). Vanilla never forgets the last such player it
/// found (`potentialTarget` is not cleared), so once found it keeps coming back to them.
#[derive(Clone)]
pub struct DefendVillage {
    base: super::super::goals::target::TargetBase,
    potential: Option<i32>,
}

impl DefendVillage {
    pub fn new() -> DefendVillage {
        DefendVillage { base: super::super::goals::target::TargetBase::new(false, true), potential: None }
    }
}

impl Goal for DefendVillage {
    fn flags(&self) -> u8 {
        flag::TARGET
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let area = m.bb().inflate(10.0, 8.0, 10.0);
        let cond = Targeting::combat().range(64.0);
        let villagers: Vec<Ent> = cx.scene.near_of(&area, Kinds::One(ty::VILLAGER)).filter(|e| e.ty == ty::VILLAGER && e.bb.intersects(&area)).cloned().collect();
        let players: Vec<Ent> = cx.scene.players().filter(|e| e.bb.intersects(&area)).cloned().collect();
        let players: Vec<Ent> = players.into_iter().filter(|p| cond.test(m, cx, p)).collect();
        for v in &villagers {
            if !cond.test(m, cx, v) {
                continue;
            }
            let Some(hated) = cx.scene.villager(v.id).map(|s| &s.hated) else { continue };
            for p in &players {
                if hated.contains(&p.uuid) {
                    self.potential = Some(p.id);
                }
            }
        }
        match self.potential.and_then(|id| cx.scene.get(id)) {
            None => false,
            Some(t) => !t.player || !t.has(Ent::SPECTATOR) && !t.has(Ent::CREATIVE),
        }
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.base.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.set_target(self.potential);
        self.base.start();
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.base.stop(m);
    }
    goal_any!();
}

pub struct IronGolem;
pub static IRON_GOLEM: IronGolem = IronGolem;

impl Behavior for IronGolem {
    fn goals(&self, m: &mut Mob) {
        m.ai.goals.add(1, MeleeAttack::new(1.0, true));
        m.ai.goals.add(2, MoveTowardsTarget::new(0.9, 32.0));
        m.ai.goals.add(2, RandomStroll::custom(0.6, back_to_village).interval(10).no_action_check(false).only_if(outside_village));
        m.ai.goals.add(4, RandomStroll::custom(0.6, stroll_in_village).interval(240).no_action_check(false));
        m.ai.goals.add(5, OfferFlower::new());
        m.ai.goals.add(7, LookAtPlayer::new(LookTarget::Player, 6.0));
        m.ai.goals.add(8, RandomLookAround::new());
        m.ai.targets.add(1, DefendVillage::new());
        m.ai.targets.add(2, HurtByTarget::new());
        m.ai.targets.add(3, NearestAttackableTarget::players(true).selector(angry_at));
        m.ai.targets.add(3, NearestAttackableTarget::of(monster, false).only(Kinds::Is(base::ENEMY)).interval(5));
        m.ai.targets.add(4, ResetUniversalAnger::new(false));
    }
    /// No idle sound on either edition (`getAmbientSound` is null).
    fn ambient_sound(&self, _m: &mut Mob) -> (&'static str, &'static str) {
        ("", "")
    }
    /// `decreaseAirSupply` gives back the air it had: it never drowns.
    fn can_breathe_underwater(&self, _m: &Mob) -> bool {
        true
    }
    /// `AbstractGolem.removeWhenFarAway`.
    fn remove_when_far_away(&self, _m: &Mob, _dist_sqr: f64) -> bool {
        false
    }
    /// `canAttackType`: never creepers, and players only if no player built it.
    fn can_attack(&self, m: &Mob, target: &Ent) -> bool {
        !(target.ty == ty::CREEPER || target.player && player_created(m))
    }
    /// `doPush`: a monster (not a creeper) it bumps into becomes its target, 1 time in 20.
    fn do_push(&self, m: &mut Mob, _cx: &mut Cx, other: &Ent) {
        if enemy(other) && other.ty != ty::CREEPER && m.rng.int(20) == 0 {
            m.set_target(Some(other.id));
        }
    }
    /// `IronGolem.doHurtTarget`: half its attack damage plus a random part of it, a toss
    /// upwards instead of a push back, the swing animation (event 4) and its own sound.
    fn do_hurt_target(&self, m: &mut Mob, cx: &mut Cx, target: i32) {
        cx.push(Action::EntityEvent { id: m.id, event: 4 });
        let f = m.attr(attr::ATTACK_DAMAGE) as f32;
        let amount = if f as i32 > 0 { f / 2.0 + m.rng.int(f as i32) as f32 } else { f };
        cx.push(Action::Hurt {
            target,
            amount,
            damage: Damage { kind: crate::game::damage::DamageKind::MobAttack, attacker: Some(m.id), direct: Some(m.id), pos: Some(m.pos), breach: 0 },
            knockback: None,
            event_only: false,
            on_hit: OnHit { push: Some([0.0, 0.4_f32 as f64, 0.0]), ..OnHit::default() },
        });
        // BDS 1.26.71 plays "throw" for the golem's swing (and the generic "attack" every
        // mob hit plays there, which Flint does not send for any mob yet).
        cx.push(own_sound(m, "entity.iron_golem.attack", "throw", 1.0, 1.0));
        m.last_hurt_mob = Some(target);
        m.last_hurt_mob_time = m.age;
    }
    /// `IronGolem.hurtServer`: the crack sound when a hit takes it past a crack level.
    fn hurt_server(&self, m: &mut Mob, cx: &mut Cx, d: Damage, amount: f32) -> Option<bool> {
        let before = crackiness(m);
        let hurt = combat::living_hurt(m, cx, d, amount);
        if hurt && crackiness(m) != before {
            cx.push(own_sound(m, "entity.iron_golem.damage", "irongolem.crack", 1.0, 1.0));
        }
        Some(hurt)
    }
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        tame::update_anger(m, cx, true);
    }
    /// `mobInteract`: an iron ingot mends 25 health (not at full health).
    fn interact(&self, m: &mut Mob, cx: &mut Cx, _player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if item_id("iron_ingot") != Some(item.id) {
            return Interact::Pass;
        }
        let before = m.health;
        combat::heal(m, 25.0);
        if m.health == before {
            return Interact::Pass;
        }
        let pitch = 1.0 + (m.rng.float() - m.rng.float()) * 0.2;
        cx.push(own_sound(m, "entity.iron_golem.repair", "irongolem.repair", 1.0, pitch));
        let mut left = item.clone();
        left.shrink(1);
        Interact::Consume(left)
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("PlayerCreated", Tag::Byte(player_created(m) as i8));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        set_player_created(m, c.int("PlayerCreated").unwrap_or(0) != 0);
    }
}
