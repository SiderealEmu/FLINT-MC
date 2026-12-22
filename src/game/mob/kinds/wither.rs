//! The wither (vanilla `WitherBoss`): three heads that shoot skulls at whatever is not
//! undead. The middle head follows its target; the other two pick their own, and on normal
//! and hard a head left idle spits blue skulls at nothing. A blow makes it break the blocks
//! around it a second later, and at half health arrows bounce off it. A wither that was just
//! built charges up for eleven seconds and then blows up.

use super::super::goal::{Goal, flag};
use super::super::goals::basic::{LookAtPlayer, LookTarget, RandomLookAround, RandomStroll, flying_pos};
use super::super::goals::monster::RangedAttack;
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget};
use super::super::goals::{Targeting, can_attack, line_of_sight};
use super::super::nav::{MoveKind, NavKind};
use super::super::scene::Ent;
use super::super::types_gen::{base, id as ty, meta};
use super::super::{Action, Cx, Damage, Difficulty, Mob, Spawned, combat, projectile as pj, types};
use super::animal::BlockTag;
use super::{Behavior, Kind};
use crate::data::blocks::{flag as bflag, registry};
use crate::game::effect::Effect;
use crate::game::{DamageKind, ItemStack, fluid};
use crate::goal_any;
use crate::nbt::{Compound, Tag};

pub struct Wither;

pub static WITHER: Wither = Wither;

/// `INVULNERABLE_TICKS`: how long a wither that was built charges up.
pub const INVULNERABLE_TICKS: i32 = 220;
/// Bedrock hears a wither charge up, ever faster (BDS 1.26.71, whose charge is 200 ticks long:
/// its ticks scaled to ours). The ticks left at each sound; Java's charges up in silence.
const CHARGE_SOUNDS: [i32; 17] = [219, 202, 177, 157, 140, 124, 111, 98, 86, 75, 64, 54, 44, 35, 26, 18, 9];
const TARGETS: [u8; 3] = [meta::WITHER_BOSS_TARGET_A, meta::WITHER_BOSS_TARGET_B, meta::WITHER_BOSS_TARGET_C];
static IMMUNE: BlockTag = BlockTag::new("wither_immune");

/// What a wither keeps between ticks.
#[derive(Clone, Copy, Debug)]
pub struct State {
    /// `nextHeadUpdate`: the tick each side head looks for something to do again.
    next: [i32; 2],
    /// `idleHeadUpdates`: how often in a row each side head found nothing.
    idle: [i32; 2],
    /// `destroyBlocksTick`: ticks until it breaks the blocks around it, after a blow.
    destroy: i32,
    /// The boss bar.
    progress: f32,
}

const START: State = State { next: [0; 2], idle: [0; 2], destroy: 0, progress: 1.0 };

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Wither(_)) {
        m.kind = Kind::Wither(START);
    }
    match &mut m.kind {
        Kind::Wither(s) => s,
        _ => unreachable!(),
    }
}

/// How full its boss bar is.
pub fn progress(m: &Mob) -> f32 {
    match &m.kind {
        Kind::Wither(s) => s.progress,
        _ => 1.0,
    }
}

/// `getInvulnerableTicks`.
pub fn invulnerable_ticks(m: &Mob) -> i32 {
    m.data.int(meta::WITHER_BOSS_ID_INV)
}

/// `isPowered`: at half its health or less nothing shot at it does anything.
pub fn powered(m: &Mob) -> bool {
    m.health <= m.max_health() / 2.0
}

/// `makeInvulnerable`: what building a wither starts.
pub fn make_invulnerable(m: &mut Mob) {
    m.data.set_int(meta::WITHER_BOSS_ID_INV, INVULNERABLE_TICKS);
    st(m).progress = 0.0;
    m.set_health(m.max_health() / 3.0);
}

/// `getAlternativeTarget`: what a head looks at, 0 for nothing.
fn head_target(m: &Mob, head: usize) -> i32 {
    m.data.int(TARGETS[head])
}

/// `LIVING_ENTITY_SELECTOR`: neither undead nor an armor stand.
fn prey(_: &Mob, _: &Cx, e: &Ent) -> bool {
    e.living() && e.ty != ty::ARMOR_STAND && !types::is(e.ty, "wither_friends")
}

/// `getHeadX`, `getHeadY` and `getHeadZ`.
fn head_pos(m: &Mob, index: usize) -> [f64; 3] {
    let scale = m.scale() as f64;
    if index == 0 {
        return [m.pos[0], m.pos[1] + 3.0 * scale, m.pos[2]];
    }
    let angle = (m.body_yaw + 180.0 * (index as f32 - 1.0)).to_radians();
    [m.pos[0] + angle.cos() as f64 * 1.3 * scale, m.pos[1] + 2.2_f32 as f64 * scale, m.pos[2] + angle.sin() as f64 * 1.3 * scale]
}

/// `performRangedAttack(head, x, y, z, dangerous)`: a skull from a head to a spot.
fn shoot_at(m: &mut Mob, cx: &mut Cx, head: usize, to: [f64; 3], dangerous: bool) {
    if !m.silent {
        cx.push(Action::LevelEvent { pos: m.block_pos(), java: 1024, bedrock: 0, data: 0 });
        cx.push(Action::ActorSound { id: m.id, name: "shoot" });
    }
    let from = head_pos(m, head);
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let dir = if l < 1.0e-5_f32 as f64 { [0.0; 3] } else { d.map(|c| c / l) };
    let mut skull = pj::wither_skull(&pj::Shooter::of_mob(m), dir, dangerous);
    skull.pos = from;
    skull.old_pos = from;
    cx.push(Action::Spawn(Spawned(Box::new(skull))));
}

/// `performRangedAttack(head, target)`: at the middle of the target.
fn shoot(m: &mut Mob, cx: &mut Cx, head: usize, target: &Ent) {
    let to = [target.pos[0], target.pos[1] + (target.eye()[1] - target.pos[1]) * 0.5, target.pos[2]];
    let dangerous = head == 0 && m.rng.float() < 0.001;
    shoot_at(m, cx, head, to, dangerous);
}

/// `WitherDoNothingGoal`: it holds still while it charges up.
struct DoNothing;

impl Goal for DoNothing {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::JUMP | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        invulnerable_ticks(m) > 0
    }
    goal_any!();
}

/// One of the two side heads' turns in `customServerAiStep`.
fn side_head(m: &mut Mob, cx: &mut Cx, i: usize) {
    let now = m.age as i32;
    if now < st(m).next[i] {
        return;
    }
    st(m).next[i] = now + 10 + m.rng.int(10);
    if matches!(cx.difficulty, Difficulty::Normal | Difficulty::Hard) {
        let idle = &mut st(m).idle[i];
        *idle += 1;
        if *idle > 16 {
            // Bored: a blue skull at a random spot.
            let to = [10.0, 5.0, 10.0].map(|r| m.rng.double() * r * 2.0 - r);
            let to = [m.pos[0] + to[0], m.pos[1] + to[1], m.pos[2] + to[2]];
            shoot_at(m, cx, i + 2, to, true);
            st(m).idle[i] = 0;
        }
    }
    let target = head_target(m, i + 1);
    if target > 0 {
        let current = cx.scene.get(target).cloned();
        match current.filter(|t| can_attack(m, cx, t) && m.dist_sqr(t.pos) <= 900.0 && line_of_sight(m, cx, t)) {
            Some(t) => {
                shoot(m, cx, i + 2, &t);
                let next = now + 40 + m.rng.int(20);
                let s = st(m);
                (s.next[i], s.idle[i]) = (next, 0);
            }
            None => m.data.set_int(TARGETS[i + 1], 0),
        }
        return;
    }
    let area = m.bb().inflate(20.0, 8.0, 20.0);
    let near: Vec<Ent> = cx.scene.near(&area).filter(|e| e.bb.intersects(&area) && prey(m, cx, e)).cloned().collect();
    let seen = Targeting::combat().range(20.0);
    let near: Vec<i32> = near.iter().filter(|e| seen.test(m, cx, e)).map(|e| e.id).collect();
    if !near.is_empty() {
        let pick = near[m.rng.int(near.len() as i32) as usize];
        m.data.set_int(TARGETS[i + 1], pick);
    }
}

/// `canDestroy`.
fn can_destroy(state: u16) -> bool {
    let reg = registry();
    !reg.info(state).has(bflag::AIR) && !IMMUNE.has(reg.block_index(state))
}

/// The blocks around it go, a second after a blow.
fn destroy_blocks(m: &mut Mob, cx: &mut Cx) {
    let at = m.block_pos();
    let (w, h) = ((m.width() / 2.0 + 1.0).floor() as i32, m.height().floor() as i32);
    let mut destroyed = false;
    for z in at[2] - w..=at[2] + w {
        for y in at[1]..=at[1] + h {
            for x in at[0] - w..=at[0] + w {
                let state = cx.view.block(x, y, z);
                if can_destroy(state) {
                    // Water and lava are broken too, and are there again at once.
                    destroyed |= fluid::legacy_block(state) != state;
                    cx.push(Action::DestroyBlock { pos: [x, y, z], drop: true, by: m.id });
                }
            }
        }
    }
    if destroyed && !m.silent {
        cx.push(Action::LevelEvent { pos: at, java: 1022, bedrock: 0, data: 0 });
        cx.push(Action::ActorSound { id: m.id, name: "break.block" });
    }
}

impl Behavior for Wither {
    fn create(&self, m: &mut Mob) {
        m.xp_reward = 50;
        m.ai.mover.kind = MoveKind::Flying { max_turn: 10, hovers: false };
        m.ai.nav.can_float = true;
        st(m);
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.goals.add(0, DoNothing);
        m.ai.goals.add(2, RangedAttack::new(1.0, 40, 40, 20.0));
        m.ai.goals.add(5, RandomStroll::custom(1.0, flying_pos));
        m.ai.goals.add(6, LookAtPlayer::new(LookTarget::Player, 8.0));
        m.ai.goals.add(7, RandomLookAround::new());
        m.ai.targets.add(1, HurtByTarget::new());
        m.ai.targets.add(2, NearestAttackableTarget::living(prey, false).interval(0));
    }
    fn nav_kind(&self, _m: &Mob) -> NavKind {
        NavKind::Fly
    }
    /// `canRide`.
    fn can_ride(&self, _m: &Mob) -> bool {
        false
    }
    /// `makeStuckInBlock` does nothing.
    fn gets_stuck(&self, _m: &Mob) -> bool {
        false
    }
    fn ambient_sound(&self, _m: &mut Mob) -> (&'static str, &'static str) {
        ("entity.wither.ambient", "ambient")
    }
    /// `checkDespawn`: it stays, but for Peaceful.
    fn pre_tick(&self, m: &mut Mob, _cx: &mut Cx) {
        m.no_action_time = 0;
    }
    fn remove_when_far_away(&self, _m: &Mob, _dist_sqr: f64) -> bool {
        false
    }
    /// The first half of `aiStep`: it keeps above its target and drifts closer.
    fn pre_ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        let mut v = [m.vel[0], m.vel[1] * 0.6, m.vel[2]];
        if let Some(t) = cx.scene.get(head_target(m, 0)).filter(|t| t.id > 0) {
            if m.pos[1] < t.pos[1] || (!powered(m) && m.pos[1] < t.pos[1] + 5.0) {
                v[1] = v[1].max(0.0);
                v[1] += 0.3 - v[1] * 0.6_f32 as f64;
            }
            let (dx, dz) = (t.pos[0] - m.pos[0], t.pos[2] - m.pos[2]);
            let l2 = dx * dx + dz * dz;
            if l2 > 9.0 {
                let l = l2.sqrt();
                v[0] += dx / l * 0.3 - v[0] * 0.6;
                v[2] += dz / l * 0.3 - v[2] * 0.6;
            }
        }
        m.vel = v;
        if v[0] * v[0] + v[2] * v[2] > 0.05 {
            m.yaw = v[2].atan2(v[0]) as f32 * (180.0 / std::f32::consts::PI) - 90.0;
        }
    }
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        let left = invulnerable_ticks(m);
        if left > 0 {
            let left = left - 1;
            st(m).progress = 1.0 - left as f32 / INVULNERABLE_TICKS as f32;
            if left == 0 {
                cx.push(Action::Explode { pos: [m.pos[0], m.eye()[1], m.pos[2]], power: 7.0, fire: false, griefing: cx.mob_griefing, by: Some(m.id) });
                if !m.silent {
                    cx.push(Action::GlobalEvent { pos: m.block_pos(), java: 1023, bedrock: "mob.wither.spawn" });
                }
            }
            if CHARGE_SOUNDS.contains(&left) && !m.silent {
                cx.push(Action::ActorSound { id: m.id, name: "spawn" });
            }
            m.data.set_int(meta::WITHER_BOSS_ID_INV, left);
            if m.age % 10 == 0 {
                combat::heal(m, 10.0);
            }
            return;
        }
        for i in 0..2 {
            side_head(m, cx, i);
        }
        let target = m.target.unwrap_or(0);
        m.data.set_int(TARGETS[0], target);
        if st(m).destroy > 0 {
            st(m).destroy -= 1;
            if st(m).destroy == 0 && cx.mob_griefing {
                destroy_blocks(m, cx);
            }
        }
        if m.age % 20 == 0 {
            combat::heal(m, 1.0);
        }
        st(m).progress = m.health / m.max_health();
    }
    fn tick(&self, m: &mut Mob, _cx: &mut Cx) {
        // Bedrock is told whether arrows bounce off.
        let shield = powered(m);
        m.data.set_attack_pose(shield as u8, false, 0);
    }
    fn perform_ranged_attack(&self, m: &mut Mob, cx: &mut Cx, target: i32, _power: f32) {
        if let Some(t) = cx.scene.get(target).cloned() {
            shoot(m, cx, 0, &t);
        }
    }
    fn hurt_server(&self, m: &mut Mob, cx: &mut Cx, d: Damage, _amount: f32) -> Option<bool> {
        if combat::invulnerable_to_source(m, cx, &d) {
            return Some(false);
        }
        let by = d.attacker.and_then(|a| cx.scene.get(a)).map(|a| a.ty);
        // `#wither_immune_to`: drowning.
        if d.kind == DamageKind::Drown || by == Some(ty::WITHER) {
            return Some(false);
        }
        if invulnerable_ticks(m) > 0 && !d.kind.bypasses_invulnerability() {
            return Some(false);
        }
        if powered(m) {
            let bounces = match d.direct.and_then(|e| cx.scene.get(e)) {
                Some(e) => types::get(e.ty).is_a(base::ABSTRACTARROW) || matches!(e.ty, ty::WIND_CHARGE | ty::ICE_BALL),
                None => matches!(d.kind, DamageKind::Arrow | DamageKind::Trident | DamageKind::WindCharge),
            };
            if bounces {
                return Some(false);
            }
        }
        if by.is_some_and(|t| types::is(t, "wither_friends")) {
            return Some(false);
        }
        let s = st(m);
        if s.destroy <= 0 {
            s.destroy = 20;
        }
        s.idle = s.idle.map(|n| n + 3);
        None
    }
    /// `addEffect`: none ever takes hold.
    fn can_be_affected(&self, _m: &Mob, _e: &Effect) -> bool {
        false
    }
    /// The nether star, which lies there twice as long as other items.
    fn drop_custom_loot(&self, m: &mut Mob, cx: &mut Cx, _d: &Damage, _by_player: bool, _looting: u8) {
        if let Some(star) = crate::data::items::item_id("nether_star") {
            cx.push(Action::DropLasting { pos: m.pos, stack: ItemStack::new(star, 1) });
        }
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("Invul", Tag::Int(invulnerable_ticks(m)));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        m.data.set_int(meta::WITHER_BOSS_ID_INV, c.int("Invul").unwrap_or(0) as i32);
    }
}
