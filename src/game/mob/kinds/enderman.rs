//! Endermen (vanilla `Enderman`) and endermites (`Endermite`).
//!
//! An enderman gets angry at a player who looks it in the eyes (unless the player wears a
//! carved pumpkin): it freezes while stared at, then hunts, teleporting away when looked at
//! up close and towards the player when far behind. Endermen dodge projectiles by
//! teleporting, teleport out of water, rain and daylight, pick up and put down blocks under
//! the mob griefing rule, and go for endermites. Endermites live two minutes unless
//! persistent, and crawl after players.

use crate::game::mob::scene::Kinds;
use crate::game::mob::drops::{self, About};
use super::super::data::Value;
use super::super::goal::{Goal, adjusted, flag, reduced};
use super::super::goals::basic::{Float, LookAtPlayer, LookTarget, RandomLookAround, RandomStroll};
use super::super::goals::combat::MeleeAttack;
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget, ResetUniversalAnger, TargetBase, follow_distance};
use super::super::goals::{Targeting, nav_of};
use super::super::scene::Ent;
use super::super::types_gen::{attr, id as ty, meta};
use super::super::{Action, Cx, Damage, Mob, combat, motion, nav, teleport, view};
use super::animal::{BlockTag, ItemTag};
use super::{Behavior, Kind, own_sound, tame};
use crate::data::blocks::registry;
use crate::game::ItemStack;
use crate::goal_any;
use crate::nbt::{Compound, Tag};

pub struct Enderman;
pub struct Endermite;

pub static ENDERMAN: Enderman = Enderman;
pub static ENDERMITE: Endermite = Endermite;

static HOLDABLE: BlockTag = BlockTag::new("enderman_holdable");
static NO_TELEPORT: BlockTag = BlockTag::new("enderman_does_not_teleport_to");
pub static GAZE_DISGUISE: ItemTag = ItemTag::new("gaze_disguise_equipment");

/// `SPEED_MODIFIER_ATTACKING`: +0.15 movement speed while it has a target.
const ATTACKING: &str = "minecraft:attacking";

/// (last stare sound, target change time, last target).
fn state(m: &mut Mob) -> (&mut i32, &mut i32, &mut Option<i32>) {
    if !matches!(m.kind, Kind::Enderman { .. }) {
        m.kind = Kind::Enderman { last_stare: i32::MIN, target_change: 0, last_target: None };
    }
    match &mut m.kind {
        Kind::Enderman { last_stare, target_change, last_target } => (last_stare, target_change, last_target),
        _ => unreachable!(),
    }
}

/// `getCarriedBlock` (0 when it carries nothing).
pub fn carried(m: &Mob) -> u16 {
    match m.data.get(meta::ENDERMAN_CARRY_STATE) {
        Value::State(s) => *s,
        _ => 0,
    }
}
pub fn set_carried(m: &mut Mob, state: u16) {
    let state = if crate::data::behavior::air(state) { 0 } else { state };
    m.data.set(meta::ENDERMAN_CARRY_STATE, Value::State(state));
}
pub fn is_creepy(m: &Mob) -> bool {
    m.data.bool(meta::ENDERMAN_CREEPY)
}
pub fn stared_at(m: &Mob) -> bool {
    m.data.bool(meta::ENDERMAN_STARED_AT)
}

/// `setTarget`'s side effects, run when the target changed: the attack speed boost, the
/// creepy look and the time of the change.
fn target_changed(m: &mut Mob, cx: &mut Cx) {
    let target = m.target;
    let age = m.age as i32;
    *state(m).2 = target;
    if target.is_none() {
        *state(m).1 = 0;
        m.data.set_bool(meta::ENDERMAN_CREEPY, false);
        m.data.set_bool(meta::ENDERMAN_STARED_AT, false);
        m.attrs.remove_modifier(attr::MOVEMENT_SPEED, ATTACKING);
    } else {
        *state(m).1 = age;
        let was = is_creepy(m);
        m.data.set_bool(meta::ENDERMAN_CREEPY, true);
        if m.attrs.modifier(attr::MOVEMENT_SPEED, ATTACKING).is_none() {
            m.attrs.set_transient(attr::MOVEMENT_SPEED, ATTACKING, 0.15, 0);
        }
        // Java clients play the stare sound themselves when the creepy look starts after a
        // stare (`onSyncedDataUpdated`); Bedrock ones hear it from the server.
        if !was && stared_at(m) && !m.silent {
            let last = state(m).0;
            if age >= last.saturating_add(400) {
                *last = age;
                let mut a = own_sound(m, "", "stare", 2.5, 1.0);
                if let Action::Sound { pos, .. } = &mut a {
                    *pos = m.eye();
                }
                cx.push(a);
            }
        }
    }
}

/// Whether the target changed since `target_changed` last ran (targets are set in many
/// places; their side effects run on the next look).
fn target_moved_on(m: &mut Mob) -> bool {
    let t = m.target;
    *state(m).2 != t
}

/// `Mob.setTarget` for the enderman's own code.
fn set_target(m: &mut Mob, cx: &mut Cx, target: Option<i32>) {
    m.set_target(target);
    target_changed(m, cx);
}

/// `isBeingStaredBy`: the player looks at the enderman's eyes (within a cone that narrows
/// with distance, with nothing solid between) and wears no carved pumpkin.
pub fn stared_by(m: &Mob, cx: &Cx, p: &Ent) -> bool {
    !GAZE_DISGUISE.has(p.armor[3]) && looking_at_me(m, cx, p, 0.025, true, false, &[m.eye()[1]])
}

/// `LivingEntity.isLookingAtMe`: `t` looks at this mob at any of the gaze heights, with
/// nothing solid between them (`see_through`: nothing but glass and the like).
pub fn looking_at_me(m: &Mob, cx: &Cx, t: &Ent, cone: f64, adjust_for_distance: bool, see_through: bool, heights: &[f64]) -> bool {
    let look = normalize(motion::view_vector(t.pitch, t.head_yaw));
    let eye = t.eye();
    for &h in heights {
        let dir = [m.pos[0] - t.pos[0], h - eye[1], m.pos[2] - t.pos[2]];
        let dist = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        let n = normalize(dir);
        let dot = look[0] * n[0] + look[1] * n[1] + look[2] * n[2];
        let to = [m.pos[0], h, m.pos[2]];
        let clear = || if see_through { view::clip_visual(cx.view, eye, to) } else { view::clip(cx.view, eye, to, false) }.is_none();
        if dot > 1.0 - cone / if adjust_for_distance { dist } else { 1.0 } && dist <= 128.0 && clear() {
            return true;
        }
    }
    false
}

fn normalize(v: [f64; 3]) -> [f64; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l < 1.0e-5 { [0.0; 3] } else { [v[0] / l, v[1] / l, v[2] / l] }
}

/// `hasIndirectPassenger`: `t` rides this mob, directly or on top of another rider.
fn carries(m: &Mob, cx: &Cx, t: &Ent) -> bool {
    let mut v = t.vehicle;
    for _ in 0..16 {
        match v {
            Some(id) if id == m.id => return true,
            Some(id) => v = cx.scene.get(id).and_then(|e| e.vehicle),
            None => return false,
        }
    }
    false
}

/// `teleport()`: somewhere within 32 blocks.
fn teleport(m: &mut Mob, cx: &mut Cx) -> bool {
    if !m.alive() {
        return false;
    }
    let x = m.pos[0] + (m.rng.double() - 0.5) * 64.0;
    let y = m.pos[1] + (m.rng.int(64) - 32) as f64;
    let z = m.pos[2] + (m.rng.double() - 0.5) * 64.0;
    teleport_to(m, cx, x, y, z)
}

/// `teleportTowards`: about 16 blocks closer to the entity.
fn teleport_towards(m: &mut Mob, cx: &mut Cx, t: &Ent) -> bool {
    let dir = normalize([m.pos[0] - t.pos[0], m.pos[1] + m.height() * 0.5 - t.eye()[1], m.pos[2] - t.pos[2]]);
    let x = m.pos[0] + (m.rng.double() - 0.5) * 8.0 - dir[0] * 16.0;
    let y = m.pos[1] + (m.rng.int(16) - 8) as f64 - dir[1] * 16.0;
    let z = m.pos[2] + (m.rng.double() - 0.5) * 8.0 - dir[2] * 16.0;
    teleport_to(m, cx, x, y, z)
}

/// `teleport(x, y, z)`: a random teleport (never onto water or `enderman_does_not_teleport_to`
/// blocks), with the portal particles between the two spots and the sound.
pub fn teleport_to(m: &mut Mob, cx: &mut Cx, x: f64, y: f64, z: f64) -> bool {
    if m.vehicle.is_some() || teleport::held(m, cx) {
        return false;
    }
    let old = m.block_pos();
    let (from, mark) = (m.pos, cx.out.len());
    let ok = teleport::random_teleport(m, cx, x, y, z, true, |s| NO_TELEPORT.has(registry().block_index(s)));
    if ok {
        cx.push(Action::GameEvent { event: crate::game::gameevent::GameEvent::Teleport, pos: from, by: Some(m.id), state: None });
    }
    if ok && !m.silent {
        let new = m.block_pos();
        let d = |a: i32, b: i32| (b - a).clamp(-127, 127) + 127;
        let packed = ((d(old[0], new[0]) & 0xFF) << 16) | ((d(old[1], new[1]) & 0xFF) << 8) | (d(old[2], new[2]) & 0xFF);
        cx.push(Action::LevelEvent { pos: old, java: 2018, bedrock: 0, data: packed });
        cx.push(Action::TeleportTrail { from, to: m.pos });
        // Vanilla plays it twice, both at the new spot (`xo` is reset by the teleport); on Bedrock
        // it sounds once where the enderman was and once where it is.
        let mut gone = own_sound(m, "", "teleport", 1.0, 1.0);
        if let Action::Sound { pos, .. } = &mut gone {
            *pos = from;
        }
        cx.push(gone);
        cx.push(own_sound(m, "entity.enderman.teleport", "teleport", 1.0, 1.0));
        cx.push(own_sound(m, "entity.enderman.teleport", "", 1.0, 1.0));
    }
    if ok {
        teleport::ask(m, cx, from, None, mark);
    }
    ok
}

/// `repeatedlyTryToTeleport`: up to 64 tries.
fn teleport_away(m: &mut Mob, cx: &mut Cx) {
    if m.vehicle.is_none() {
        for _ in 0..64 {
            if teleport(m, cx) {
                return;
            }
        }
    }
}

// ----- goals -----

/// `EndermanFreezeWhenLookedAt`: stand still, looking back, while the target player stares
/// within 16 blocks.
#[derive(Clone)]
struct FreezeWhenLookedAt {
    target: Option<i32>,
}

impl Goal for FreezeWhenLookedAt {
    fn flags(&self) -> u8 {
        flag::JUMP | flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.target = m.target;
        match m.target.and_then(|t| cx.scene.get(t)) {
            Some(t) if t.player => m.dist_sqr(t.pos) <= 256.0 && stared_by(m, cx, t),
            _ => false,
        }
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        nav_of(m).stop();
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let Some(t) = self.target.and_then(|t| cx.scene.get(t)) {
            let p = [t.pos[0], t.eye()[1], t.pos[2]];
            nav::look_at(m, p);
        }
    }
    goal_any!();
}

/// `EndermanLookForPlayerGoal`: a player who stares (or whom it is angry at) becomes the
/// target after a short delay; then it teleports away when stared at close up and towards
/// the player when more than 16 blocks behind.
#[derive(Clone)]
struct LookForPlayer {
    base: TargetBase,
    /// `NearestAttackableTargetGoal.target`.
    target: Option<i32>,
    pending: Option<i32>,
    aggro_time: i32,
    teleport_time: i32,
}

impl LookForPlayer {
    fn new() -> LookForPlayer {
        LookForPlayer { base: TargetBase::new(false, false), target: None, pending: None, aggro_time: 0, teleport_time: 0 }
    }
}

/// `isAngerInducing`.
fn anger_inducing(m: &Mob, cx: &Cx, p: &Ent) -> bool {
    (stared_by(m, cx, p) || tame::is_angry_at(m, cx, p)) && !carries(m, cx, p)
}

impl Goal for LookForPlayer {
    fn flags(&self) -> u8 {
        flag::TARGET
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        // `getNearestPlayer(startAggroTargetConditions)`: nearest to the mob's feet.
        let cond = Targeting::combat().range(follow_distance(m));
        let mut cands: Vec<(f64, Ent)> = cx.scene.players().filter(|p| anger_inducing(m, cx, p)).map(|p| (m.dist_sqr(p.pos), p.clone())).collect();
        cands.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.pending = cands.into_iter().find(|(_, p)| cond.test(m, cx, p)).map(|(_, p)| p.id);
        self.pending.is_some()
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.aggro_time = adjusted(self, 5);
        self.teleport_time = 0;
        m.data.set_bool(meta::ENDERMAN_STARED_AT, true);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.pending = None;
        self.base.stop(m);
        target_changed(m, cx);
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if let Some(p) = self.pending {
            let Some(p) = cx.scene.get(p).cloned() else { return false };
            if !anger_inducing(m, cx, &p) {
                return false;
            }
            m.look_at_entity(&p, 10.0, 10.0);
            return true;
        }
        if let Some(t) = self.target.and_then(|t| cx.scene.get(t)).cloned() {
            if carries(m, cx, &t) {
                return false;
            }
            // `continueAggroTargetConditions`: combat checks only, any distance, unseen too.
            if Targeting::combat().ignore_line_of_sight().test(m, cx, &t) {
                return true;
            }
        }
        self.base.can_continue(m, cx)
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if m.target.is_none() {
            self.target = None;
        }
        if let Some(p) = self.pending {
            self.aggro_time -= 1;
            if self.aggro_time <= 0 {
                self.target = Some(p);
                self.pending = None;
                set_target(m, cx, Some(p));
                self.base.start();
            }
            return;
        }
        let Some(t) = self.target.and_then(|t| cx.scene.get(t)).cloned() else { return };
        if m.vehicle.is_some() {
            return;
        }
        if stared_by(m, cx, &t) {
            if m.dist_sqr(t.pos) < 16.0 {
                teleport(m, cx);
            }
            self.teleport_time = 0;
        } else if m.dist_sqr(t.pos) > 256.0 {
            let due = self.teleport_time >= adjusted(self, 30);
            self.teleport_time += 1;
            if due && teleport_towards(m, cx, &t) {
                self.teleport_time = 0;
            }
        }
    }
    goal_any!();
}

/// `EndermanTakeBlockGoal`: now and then, pick up a holdable block within reach.
#[derive(Clone)]
struct TakeBlock;

impl Goal for TakeBlock {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        carried(m) == 0 && cx.mob_griefing && m.rng.int(reduced(20)) == 0
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let x = (m.pos[0] - 2.0 + m.rng.double() * 4.0).floor() as i32;
        let y = (m.pos[1] + m.rng.double() * 3.0).floor() as i32;
        let z = (m.pos[2] - 2.0 + m.rng.double() * 4.0).floor() as i32;
        let state = cx.view.block(x, y, z);
        let b = m.block_pos();
        let from = [b[0] as f64 + 0.5, y as f64 + 0.5, b[2] as f64 + 0.5];
        let to = [x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5];
        // `clip` misses only when nothing is in the way, and then reports the end block.
        let hit = view::clip_outline(cx.view, from, to).map_or([to[0].floor() as i32, to[1].floor() as i32, to[2].floor() as i32], |h| h.1);
        if HOLDABLE.has(registry().block_index(state)) && hit == [x, y, z] {
            cx.push(Action::TakeBlock { by: m.id, pos: [x, y, z], state });
        }
    }
    goal_any!();
}

/// `EndermanLeaveBlockGoal`: rarely, put the carried block down on a full block nearby.
#[derive(Clone)]
struct LeaveBlock;

impl Goal for LeaveBlock {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        carried(m) != 0 && cx.mob_griefing && m.rng.int(reduced(2000)) == 0
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let x = (m.pos[0] - 1.0 + m.rng.double() * 2.0).floor() as i32;
        let y = (m.pos[1] + m.rng.double() * 2.0).floor() as i32;
        let z = (m.pos[2] - 1.0 + m.rng.double() * 2.0).floor() as i32;
        let held = carried(m);
        if held == 0 {
            return;
        }
        let r = registry();
        let target = cx.view.block(x, y, z);
        let below = cx.view.block(x, y - 1, z);
        let full_below = r.shapes[r.info(below).shape as usize].as_slice() == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
        if crate::data::behavior::air(target) && !crate::data::behavior::air(below) && r.block_of(below).name != "bedrock" && full_below {
            // The sim shapes it from its neighbours and checks it can stay and nothing is in
            // the way.
            cx.push(Action::PlaceCarried { by: m.id, pos: [x, y, z], state: held });
        }
    }
    goal_any!();
}

/// `ClimbOnTopOfPowderSnowGoal`: jump up out of powder snow (for mobs that walk on it).
#[derive(Clone)]
pub(super) struct ClimbOnTopOfPowderSnow;

impl Goal for ClimbOnTopOfPowderSnow {
    fn flags(&self) -> u8 {
        flag::JUMP
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !((m.was_in_powder_snow || m.in_powder_snow) && m.tagged("powder_snow_walkable_mobs")) {
            return false;
        }
        let b = m.block_pos();
        let above = cx.view.block(b[0], b[1] + 1, b[2]);
        let r = registry();
        r.block_of(above).name == "powder_snow" || r.shapes[r.info(above).shape as usize].is_empty()
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.jump.jump();
    }
    goal_any!();
}

fn endermite(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::ENDERMITE
}

impl Behavior for Enderman {
    fn create(&self, m: &mut Mob) {
        m.ai.set_malus(super::super::blocks::PathType::Water, -1.0);
        state(m);
    }
    fn goals(&self, m: &mut Mob) {
        let float = Float::new(m);
        m.ai.goals.add(0, float);
        m.ai.goals.add(1, FreezeWhenLookedAt { target: None });
        m.ai.goals.add(2, MeleeAttack::new(1.0, false));
        m.ai.goals.add(7, RandomStroll::avoiding_water_with(1.0, 0.0));
        m.ai.goals.add(8, LookAtPlayer::new(LookTarget::Player, 8.0));
        m.ai.goals.add(8, RandomLookAround::new());
        m.ai.goals.add(10, LeaveBlock);
        m.ai.goals.add(11, TakeBlock);
        m.ai.targets.add(1, LookForPlayer::new());
        m.ai.targets.add(2, HurtByTarget::new());
        m.ai.targets.add(3, NearestAttackableTarget::of(endermite, true).only(Kinds::One(ty::ENDERMITE)));
        m.ai.targets.add(4, ResetUniversalAnger::new(false));
    }
    fn walk_target_value(&self, _m: &Mob, _cx: &Cx, _p: [i32; 3]) -> f32 {
        0.0
    }
    fn sensitive_to_water(&self, _m: &Mob) -> bool {
        true
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        if is_creepy(m) { ("entity.enderman.scream", "mad") } else { ("entity.enderman.ambient", "ambient") }
    }
    fn living_ai_step(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        // `aiStep` updates the anger before the living step.
        tame::update_anger(m, cx, true);
        if target_moved_on(m) {
            target_changed(m, cx);
        }
        false
    }
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        if target_moved_on(m) {
            target_changed(m, cx);
        }
        // `customServerAiStep`: a calm enderman in daylight under the open sky teleports off.
        if cx.is_bright_outside() && m.age as i64 >= *state(m).1 as i64 + 600 {
            let br = m.light_value(cx);
            if br > 0.5 && nav::can_see_sky(cx.view, m.block_pos()) && m.rng.float() * 30.0 < (br - 0.4) * 2.0 {
                set_target(m, cx, None);
                teleport(m, cx);
            }
        }
    }
    fn hurt_server(&self, m: &mut Mob, cx: &mut Cx, d: Damage, amount: f32) -> Option<bool> {
        if combat::invulnerable_to(m, cx, &d) {
            return Some(false);
        }
        if d.kind.is_projectile() && m.vehicle.is_none() {
            teleport_away(m, cx);
            return Some(false);
        }
        let hurt = combat::living_hurt(m, cx, d, amount);
        let by_living = d.attacker.and_then(|a| cx.scene.get(a)).is_some_and(|e| e.living());
        if !by_living && m.rng.int(10) != 0 {
            teleport(m, cx);
        }
        Some(hurt)
    }
    fn potion_hurt(&self, m: &mut Mob, cx: &mut Cx, d: Damage, amount: f32, water: bool) -> bool {
        if combat::invulnerable_to(m, cx, &d) {
            return false;
        }
        // Only water (`hurts_water_sensitive_entities`) hurts it; any splash makes it go.
        let hurt = water && combat::living_hurt(m, cx, d, amount);
        teleport_away(m, cx);
        hurt
    }
    fn projectile_side_effects(&self, _m: &Mob, hurt: bool) -> bool {
        hurt
    }
    fn drop_custom_loot(&self, m: &mut Mob, cx: &mut Cx, _d: &Damage, _by_player: bool, _looting: u8) {
        let held = carried(m);
        if held == 0 {
            return;
        }
        // Mined with an enchanted diamond axe (Silk Touch I).
        let mut axe = ItemStack::new(crate::data::items::item_id("diamond_axe").unwrap_or(0), 1);
        let local = crate::game::mob::difficulty::at(cx, m.block_pos());
        crate::game::enchant_provider::enchant(&mut axe, "enderman_loot_drop", local.special(), &mut m.rng);
        let block = crate::data::blocks::registry().block_index(held);
        drops::drop(m, cx, crate::data::items::block_extra(block).loot, About::Held(held, axe));
    }
    fn requires_persistence(&self, m: &Mob) -> bool {
        m.leash.is_some() || carried(m) != 0
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        let held = carried(m);
        if held != 0 {
            c.insert("carriedBlockState", crate::world::chunk::state_tag(held));
        }
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        let held = c.get("carriedBlockState").and_then(crate::world::chunk::state_of).unwrap_or(0);
        set_carried(m, held);
        // (Its target is read with its anger, and what goes with a new target looks at its speed.)
        m.attrs.touch(attr::MOVEMENT_SPEED);
    }
}

// ----- endermites -----

fn life(m: &mut Mob) -> &mut i32 {
    if !matches!(m.kind, Kind::Endermite { .. }) {
        m.kind = Kind::Endermite { life: 0 };
    }
    match &mut m.kind {
        Kind::Endermite { life } => life,
        _ => unreachable!(),
    }
}

impl Behavior for Endermite {
    fn create(&self, m: &mut Mob) {
        m.xp_reward = 3;
        life(m);
    }
    fn goals(&self, m: &mut Mob) {
        let float = Float::new(m);
        m.ai.goals.add(1, float);
        m.ai.goals.add(1, ClimbOnTopOfPowderSnow);
        m.ai.goals.add(2, MeleeAttack::new(1.0, false));
        m.ai.goals.add(3, RandomStroll::avoiding_water(1.0));
        m.ai.goals.add(7, LookAtPlayer::new(LookTarget::Player, 8.0));
        m.ai.goals.add(8, RandomLookAround::new());
        m.ai.targets.add(1, HurtByTarget::new().alert_others());
        m.ai.targets.add(2, NearestAttackableTarget::players(true));
    }
    /// `MovementEmission.EVENTS`: no step sounds.
    fn step_sound(&self, _m: &mut Mob, _cx: &mut Cx, _pos: [i32; 3], _state: u16) {}
    fn pre_tick(&self, m: &mut Mob, _cx: &mut Cx) {
        // `tick` turns the body to the head's yaw first...
        m.body_yaw = m.yaw;
    }
    fn tick(&self, m: &mut Mob, _cx: &mut Cx) {
        // ...and `setYBodyRot` turns the mob with its body.
        m.yaw = m.body_yaw;
    }
    fn ai_step(&self, m: &mut Mob, _cx: &mut Cx) {
        if !m.persistent {
            *life(m) += 1;
        }
        if *life(m) >= 2400 {
            m.removed = true;
        }
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        let life = match m.kind {
            Kind::Endermite { life } => life,
            _ => 0,
        };
        c.insert("Lifetime", Tag::Int(life));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        *life(m) = c.int("Lifetime").unwrap_or(0) as i32;
    }
}
